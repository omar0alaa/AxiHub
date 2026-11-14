//! `Hub`: the async Rust API of the core, the one the desktop shell and the CLI use.
//! The UniFFI surface (`ffi::AxiHub`) wraps the same object.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use iroh::{EndpointId, SecretKey};
use tokio::{
    sync::{Notify, broadcast},
    task::JoinHandle,
};

use crate::{
    caps,
    clipboard::ClipState,
    conn::PeerState,
    discovery::{DiscoveryStatus, NearbyEntry, SelfCheck},
    error::{CoreError, Result},
    events::{Events, install_tracing},
    files::{FilesState, TransferItemObserver, TransferSource, TransferWriter},
    history::HistoryStore,
    net::{self, Net},
    notifications::{self, NotifState},
    pairing::PairingState,
    status::{self, StatusProvider, StatusState},
    storage::{
        features::{FeatureStore, default_receive_dir},
        secret_store::{SecretStore, default_secret_store, load_or_create_key},
        settings::{SettingsStore, host_name, validate_name},
        trust::TrustStore,
    },
    types::*,
};

/// Platform pieces a shell can supply when starting the core. Anything left `None` gets the
/// built-in default.
#[derive(Default, Clone)]
pub struct StartOptions {
    /// Default: DPAPI on Windows, the plain-file fallback elsewhere.
    pub secret_store: Option<Arc<dyn SecretStore>>,
    /// Default: `status::SystemStatusProvider` (Windows and Linux battery, network type).
    pub status_provider: Option<Arc<dyn StatusProvider>>,
    /// Settings to apply (and save) before the network starts, for example
    /// `local_network_only` from a command-line flag. `None` keeps the stored settings.
    pub settings: Option<SettingsPatch>,
    /// mDNS service name. Default `axihub0`. Tests use another one so they stay invisible to
    /// real devices on the network.
    pub mdns_service: Option<String>,
    /// Timing of the discovery self-check. Default: `SelfCheck::default()` (check every 10 s,
    /// rebuild after 45 s without sending). Tests shorten it.
    pub self_check: Option<SelfCheck>,
}

/// A running hub. Cheap to clone; all clones control the same hub.
///
/// Must be started inside a tokio runtime (multi-threaded); the hub spawns its tasks on it.
#[derive(Clone)]
pub struct Hub {
    pub(crate) inner: Arc<Inner>,
}

pub(crate) struct Inner {
    pub data_dir: PathBuf,
    pub device_type: DeviceType,
    pub app_version: String,
    pub config_port: u16,
    pub secret: SecretKey,
    pub id: EndpointId,
    pub ev: Arc<Events>,
    pub settings: Mutex<SettingsStore>,
    pub trust: Mutex<TrustStore>,
    net: RwLock<Option<Arc<Net>>>,
    pub mdns_service: String,
    pub nearby: Mutex<HashMap<EndpointId, NearbyEntry>>,
    /// The nearby list last sent as an event: `nearby_changed` goes out only when it differs.
    nearby_sent: Mutex<Option<Vec<NearbyDevice>>>,
    /// Rate limit for `paired_changed` caused by address churn only (see `note_addresses_changed`).
    pub addr_emit: Mutex<AddrEmit>,
    pub peers: Mutex<HashMap<EndpointId, PeerState>>,
    pub pairing: Mutex<PairingState>,
    /// Wakes the connection manager.
    pub wake: Notify,
    /// Signalled whenever a session becomes ready (for `ping` waiting on a dial).
    pub session_ready: Notify,
    pub status: StatusState,
    pub self_check: SelfCheck,
    pub running: AtomicBool,
    /// The runtime the hub was started on: commands called from other threads spawn here.
    pub rt: tokio::runtime::Handle,
    /// What this device offers in its hello (`caps::own_capabilities`).
    pub own_caps: Vec<Capability>,
    pub notification_source: bool,
    /// Phase 2 settings (`features.json`).
    pub features: Mutex<FeatureStore>,
    pub clip: ClipState,
    pub notif: NotifState,
    pub files: FilesState,
    /// Signalled when a session becomes ready, for transfers waiting to resume.
    pub files_wake: Notify,
    pub rings: crate::link_ring::Rings,
    tasks: Mutex<Vec<JoinHandle<()>>>,
    restart_lock: tokio::sync::Mutex<()>,
}

impl Hub {
    /// Loads (or creates) the identity, settings and paired list from `config.data_dir`, binds
    /// the network endpoint, starts mDNS and begins connecting to paired devices. Returns once
    /// the endpoint is bound; it never waits for the internet.
    pub async fn start(config: HubConfig, options: StartOptions) -> Result<Hub> {
        if config.data_dir.trim().is_empty() {
            return Err(CoreError::invalid("data_dir must not be empty"));
        }
        let data_dir = PathBuf::from(&config.data_dir);
        std::fs::create_dir_all(&data_dir).map_err(|e| CoreError::storage(format!("{}: {e}", data_dir.display())))?;

        let ev = Events::new(config.log_level);
        install_tracing(&ev, &config.iroh_log_filter);

        let store = options.secret_store.clone().unwrap_or_else(|| default_secret_store(&data_dir));
        ev.info(format!("secret key store: {}", store.describe()));
        let (secret, legacy_name) = load_or_create_key(store.as_ref(), &data_dir, &ev)?;

        let default_name = [config.default_device_name.clone(), legacy_name.unwrap_or_default(), host_name()]
            .into_iter()
            .find_map(|n| validate_name(&n).ok())
            .unwrap_or_else(|| "AxiHub device".into());
        let mut settings = SettingsStore::load(&data_dir, &default_name).map_err(CoreError::storage)?;
        if let Some(mut patch) = options.settings.clone() {
            if let Some(n) = &patch.device_name {
                patch.device_name = Some(validate_name(n).map_err(CoreError::InvalidArgument)?);
            }
            settings.apply(&patch).map_err(CoreError::storage)?;
        }
        let trust = TrustStore::load(&data_dir).map_err(CoreError::storage)?;
        let provider = options.status_provider.clone().unwrap_or_else(status::default_provider);
        let features = FeatureStore::load(&data_dir, default_receive_dir(&data_dir, &config.default_receive_dir)).map_err(CoreError::storage)?;
        let (history, wiped) = HistoryStore::open(&data_dir.join("history.db"), &secret.to_bytes())
            .map_err(|e| CoreError::storage(format!("history store: {e:#}")))?;
        if wiped {
            ev.warn("the notification history was written under another device key and cannot be read; it was emptied");
        }
        let (notif, notif_out) = NotifState::new(history, data_dir.join("icons"));
        let clip = ClipState::new(&data_dir);
        let app_version =
            if config.app_version.trim().is_empty() { env!("CARGO_PKG_VERSION").to_string() } else { config.app_version.clone() };

        let inner = Arc::new(Inner {
            data_dir,
            device_type: config.device_type,
            app_version,
            config_port: config.port,
            id: secret.public(),
            secret,
            ev,
            settings: Mutex::new(settings),
            trust: Mutex::new(trust),
            net: RwLock::new(None),
            mdns_service: options.mdns_service.clone().unwrap_or_else(|| net::MDNS_SERVICE.to_string()),
            nearby: Mutex::new(HashMap::new()),
            nearby_sent: Mutex::new(None),
            addr_emit: Mutex::new(AddrEmit::default()),
            peers: Mutex::new(HashMap::new()),
            pairing: Mutex::new(PairingState::new()),
            wake: Notify::new(),
            session_ready: Notify::new(),
            status: StatusState::new(provider),
            self_check: options.self_check.unwrap_or_default(),
            running: AtomicBool::new(true),
            tasks: Mutex::new(vec![]),
            restart_lock: tokio::sync::Mutex::new(()),
            rt: tokio::runtime::Handle::current(),
            own_caps: caps::own_capabilities(config.notification_source),
            notification_source: config.notification_source,
            features: Mutex::new(features),
            clip,
            notif,
            files: FilesState::new(),
            files_wake: Notify::new(),
            rings: Default::default(),
        });

        inner.start_network().await?;
        let me = inner.self_info();
        inner.ev.info(format!(
            "hub started: '{}' ({}, {}) id {} core {} paired devices: {}",
            me.name,
            me.device_type.as_str(),
            me.platform.as_str(),
            me.id,
            env!("CARGO_PKG_VERSION"),
            inner.trust.lock().unwrap().all().len()
        ));
        let manager = tokio::spawn(inner.clone().run_manager());
        let status = tokio::spawn(inner.clone().run_status());
        let notif_sender = tokio::spawn(notifications::run_sender(Arc::downgrade(&inner), notif_out));
        let pruner = tokio::spawn(inner.clone().run_history_pruner());
        let sweeper = tokio::spawn(inner.clone().run_transfer_sweeper());
        inner.tasks.lock().unwrap().extend([manager, status, notif_sender, pruner, sweeper]);
        inner.trigger_all_dials(true);
        Ok(Hub { inner })
    }

    /// Events from now on. See `HubEvent`. A receiver that lags behind gets
    /// `RecvError::Lagged`; it can then refresh with `list_paired`, `list_nearby` and `get_self`.
    pub fn subscribe(&self) -> broadcast::Receiver<HubEvent> {
        self.inner.ev.subscribe()
    }

    pub fn get_self(&self) -> SelfInfo {
        self.inner.self_info()
    }

    pub fn list_paired(&self) -> Vec<PairedDevice> {
        self.inner.paired_list()
    }

    pub fn list_nearby(&self) -> Vec<NearbyDevice> {
        self.inner.nearby_list()
    }

    /// Incoming confirmation-code requests are considered only while this is true. The shell
    /// sets it while its pairing screen is visible. (Token requests need an active offer
    /// instead; see `create_pairing_offer`.)
    pub fn set_pairing_open(&self, open: bool) {
        self.inner.set_pairing_open(open);
    }

    /// Starts pairing by confirmation code with a device from `list_nearby`. Returns at once
    /// with the session in stage `connecting`; progress arrives as `pairing_changed` events.
    pub async fn pair_with_nearby(&self, device_id: &str) -> Result<PairingSession> {
        self.inner.ensure_running()?;
        self.inner.clone().pair_with_nearby(device_id)
    }

    /// Creates a one-time pairing token, valid two minutes, replacing any previous offer.
    pub fn create_pairing_offer(&self) -> Result<PairingOffer> {
        self.inner.ensure_running()?;
        Ok(self.inner.create_offer())
    }

    pub fn cancel_pairing_offer(&self) {
        self.inner.cancel_offer();
    }

    /// Pairs using another device's token (scanned or pasted). Returns at once with the
    /// session; progress arrives as `pairing_changed` events.
    pub async fn accept_pairing_token(&self, token: &str) -> Result<PairingSession> {
        self.inner.ensure_running()?;
        self.inner.clone().accept_token(token)
    }

    /// The user's answer to a session in stage `awaiting_confirmation`.
    pub fn confirm_pairing(&self, session_id: &str, accept: bool) -> Result<()> {
        self.inner.confirm_pairing(session_id, accept)
    }

    /// Stops a running pairing session (either direction); it ends as `cancelled`. The other
    /// device sees its session end too (`declined`, "cancelled on the other device", when this
    /// device answered the request; `failed` when this device started it).
    pub fn cancel_pairing(&self, session_id: &str) -> Result<()> {
        self.inner.cancel_pairing(session_id)
    }

    /// Pairing sessions that have not ended, oldest first (for a UI that reloads).
    pub fn list_pairing_sessions(&self) -> Vec<PairingSession> {
        self.inner.active_pairings()
    }

    /// The value last given to `set_pairing_open` (false at start).
    pub fn get_pairing_open(&self) -> bool {
        self.inner.pairing_open()
    }

    /// Removes the device from the trust list and tells it (`pair.revoke`) if it is reachable.
    pub async fn unpair(&self, device_id: &str) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.clone().unpair(device_id).await
    }

    pub fn set_capability_enabled(&self, device_id: &str, capability_id: &str, enabled: bool) -> Result<()> {
        self.inner.set_capability_enabled(device_id, capability_id, enabled)
    }

    /// Round trip over the device's session, dialling first if needed.
    pub async fn ping(&self, device_id: &str) -> Result<PingResult> {
        self.inner.ensure_running()?;
        self.inner.clone().ping(device_id).await
    }

    pub fn get_settings(&self) -> Settings {
        self.inner.settings.lock().unwrap().get()
    }

    /// Changes settings. A new `device_name` is announced on the LAN and sent to connected
    /// devices; switching `local_network_only` rebinds the network endpoint (connections drop
    /// and come back within seconds).
    pub async fn update_settings(&self, patch: SettingsPatch) -> Result<Settings> {
        self.inner.ensure_running()?;
        self.inner.clone().update_settings(patch).await
    }

    /// Writes the in-memory log to `<data_dir>/logs/` and returns the file's path.
    pub fn export_logs(&self) -> Result<String> {
        let me = self.inner.self_info();
        let header = format!(
            "AxiHub core {} log export\ndevice '{}' {} ({}, {}) app {}\npaired: {}\n",
            env!("CARGO_PKG_VERSION"),
            me.name,
            me.id,
            me.device_type.as_str(),
            me.platform.as_str(),
            me.app_version,
            self.inner.trust.lock().unwrap().all().iter().map(|d| format!("'{}' {}", d.name, d.id)).collect::<Vec<_>>().join(", ")
        );
        let path = self.inner.ev.export(&self.inner.data_dir.join("logs"), &header)?;
        Ok(path.display().to_string())
    }

    /// Android: call on every network change (iroh cannot see them from native code there).
    /// Desktops may call it too; the core also watches its addresses itself.
    pub async fn network_changed(&self) {
        if self.inner.ensure_running().is_ok() {
            self.inner.clone().network_changed().await;
        }
    }

    /// Rebuilds local discovery (mDNS) from scratch and redials paired devices: the remedy a
    /// user can reach from the settings when this device seems invisible. The core also does
    /// this by itself when its self-check finds that discovery stopped sending.
    pub async fn restart_discovery(&self) -> Result<()> {
        self.inner.ensure_running()?;
        let net = self.inner.net()?;
        self.inner.ev.info("[mdns] restart requested");
        self.inner.rebuild_mdns(&net, "restart requested")?;
        self.inner.trigger_all_dials(false);
        Ok(())
    }

    /// The state of local discovery: the current mDNS instance and its counters. For
    /// diagnostics and tests; the same figures go to the log as a periodic summary.
    pub fn discovery_status(&self) -> Option<DiscoveryStatus> {
        self.inner.discovery_status()
    }

    /// Test hook: the current discoverer drops this percentage of the answers it receives (as
    /// lossy Wi-Fi multicast does). Applies to the current mDNS instance only.
    #[doc(hidden)]
    pub fn set_discovery_loss_for_test(&self, percent: u8) {
        self.inner.set_discovery_loss(percent);
    }

    /// Test hook: silences the current discoverer, as if every packet it sent were lost.
    #[doc(hidden)]
    pub fn mute_discovery_for_test(&self, muted: bool) {
        self.inner.mute_discovery(muted);
    }

    /// Android: a device found by the platform's own service discovery (NsdManager).
    /// `instance` is the service instance name (52-character base32 key) or a hex device ID,
    /// `user_data` the TXT attribute `user-data`, `addrs` "ip:port" strings.
    pub fn add_nearby_hint(&self, instance: &str, user_data: &str, addrs: &[String]) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.add_hint(instance, user_data, addrs)
    }

    /// Tells the core that battery, charging or network may have changed, so it reads the
    /// `StatusProvider` now instead of at the next poll.
    pub fn status_changed(&self) {
        self.inner.status.wake.notify_one();
    }

    /// The buffered log entries, oldest first: the last `max`, or all of them (up to 5000)
    /// when `max` is 0.
    pub fn recent_logs(&self, max: usize) -> Vec<LogEntry> {
        self.inner.ev.recent(if max == 0 { usize::MAX } else { max })
    }

    /// The addresses iroh reports for the endpoint ("ip:port"), for diagnostics. The mDNS
    /// advertisement is a filtered subset (see `net::lan`).
    pub fn local_addrs(&self) -> Vec<String> {
        self.inner.net().map(|n| n.local_addrs().iter().map(|a| a.to_string()).collect()).unwrap_or_default()
    }

    pub fn data_dir(&self) -> &Path {
        &self.inner.data_dir
    }

    pub fn is_running(&self) -> bool {
        self.inner.running.load(Ordering::SeqCst)
    }

    /// Closes every connection gracefully (finish the stream, wait for the acknowledgement,
    /// close with code 0), then the endpoint. Safe to call more than once.
    pub async fn shutdown(&self) {
        self.inner.shutdown().await;
    }

    // ---------------------------------------------------------------- phase 2: clipboard

    /// The local clipboard changed (the shell's listener). Dropped when `sensitive`, when it is
    /// the content this device just received, or when `auto_send` is off (then it is only kept
    /// for `send_clipboard`). Images are read from `data_path` (the core keeps its own copy).
    /// Returns at once; sending happens in the background.
    ///
    /// `content` may be `None` only when `sensitive` is true: a shell that does not read private
    /// content has nothing to pass.
    pub fn clipboard_local_changed(&self, content: Option<ClipboardContent>, sensitive: bool) -> Result<()> {
        self.inner.clipboard_local_changed(content, sensitive)
    }

    /// Sends the current local clipboard now, to one device or (`None`) to every connected device
    /// that takes it, whatever `auto_send` says.
    pub async fn send_clipboard(&self, device_id: Option<&str>) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.send_clipboard(device_id).await
    }

    pub fn get_clipboard_settings(&self) -> ClipboardSettings {
        self.inner.get_clipboard_settings()
    }

    pub fn update_clipboard_settings(&self, patch: ClipboardSettingsPatch) -> Result<ClipboardSettings> {
        self.inner.update_clipboard_settings(&patch)
    }

    /// The most recent content synced in either direction.
    pub fn get_last_clipboard(&self) -> Option<ClipboardContent> {
        self.inner.get_last_clipboard()
    }

    // ---------------------------------------------------------------- phase 2: notifications (source)

    /// A notification was posted or updated on this device (the shell's listener). Needs
    /// `HubConfig.notification_source`.
    pub fn notification_posted(&self, notification: PostedNotification) -> Result<()> {
        self.inner.notification_posted(notification)
    }

    /// A notification of this device was dismissed or cancelled locally.
    pub fn notification_removed(&self, key: &str) -> Result<()> {
        self.inner.notification_removed(key)
    }

    /// Apps that posted notifications here, with their mode, sorted by name.
    pub fn list_notification_apps(&self) -> Result<Vec<NotificationApp>> {
        self.inner.list_notification_apps()
    }

    /// `sync` (default), `no_history` or `off`. Applied at once here and on every device.
    pub fn set_notification_app_mode(&self, app_id: &str, mode: NotificationAppMode) -> Result<()> {
        self.inner.set_notification_app_mode(app_id, mode)
    }

    // ---------------------------------------------------------------- phase 2: notifications (sink)

    /// Stored notifications of a device (this one included), newest first (by `seq`). `limit` 0
    /// means 50 (at most 500). `query` matches title, text and app name, ignoring case.
    pub fn list_notifications(
        &self,
        source: &str,
        state: NotificationListState,
        before_seq: Option<u64>,
        limit: u32,
        query: Option<&str>,
        app_id: Option<&str>,
    ) -> Result<Vec<NotificationItem>> {
        self.inner.list_notifications(source, state, before_seq, limit, query, app_id)
    }

    /// Asks the source to perform an action or send a reply. `Unreachable` when it is offline.
    pub async fn notification_action(&self, source: &str, key: &str, action_id: &str, text: Option<String>) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.notification_action(source, key, action_id, text).await
    }

    /// Dismisses a notification here and on its source; remembered and delivered on reconnect
    /// when the source is offline.
    pub async fn notification_dismiss(&self, source: &str, key: &str) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.notification_dismiss(source, key).await
    }

    /// Path of the cached PNG for an icon hash, or `None` until it has been fetched (a fetch
    /// starts if a source that uses it is connected).
    pub fn get_notification_icon(&self, hash: &str) -> Result<Option<String>> {
        self.inner.get_notification_icon(hash)
    }

    /// The icon's PNG bytes (for a UI that cannot read files), or `None` until it has been fetched.
    pub fn get_notification_icon_png(&self, hash: &str) -> Result<Option<Vec<u8>>> {
        self.inner.get_notification_icon_png(hash)
    }

    /// The apps present in this device's stored history of a device (any state), sorted by
    /// name, with counts: the history view's app filter.
    pub fn list_notification_history_apps(&self, source: &str) -> Result<Vec<HistoryApp>> {
        self.inner.list_notification_history_apps(source)
    }

    /// Deletes this device's stored copy of dismissed notifications, of one device or all.
    /// Notifications still showing stay.
    pub fn clear_notification_history(&self, source: Option<&str>) -> Result<()> {
        self.inner.clear_notification_history(source)
    }

    pub fn get_notification_settings(&self) -> NotificationSettings {
        self.inner.get_notification_settings()
    }

    pub fn update_notification_settings(&self, patch: NotificationSettingsPatch) -> Result<NotificationSettings> {
        self.inner.update_notification_settings(&patch)
    }

    // ---------------------------------------------------------------- phase 2: files and links

    /// Offers files and folders (as their files, keeping the structure) to a device.
    pub async fn send_files(&self, device_id: &str, paths: &[String]) -> Result<Transfer> {
        self.inner.ensure_running()?;
        self.inner.send_files(device_id, paths).await
    }

    /// Offers items read through a callback (Android content URIs). Names may contain `/`.
    pub async fn send_streams(&self, device_id: &str, items: Vec<TransferItem>, source: Arc<dyn TransferSource>) -> Result<Transfer> {
        self.send_streams_observed(device_id, items, source, None).await
    }

    /// Like `send_streams`, and `observer` is told when the core is done reading each item
    /// (`TransferItemObserver`), so the shell can release what it holds for it.
    pub async fn send_streams_observed(
        &self,
        device_id: &str,
        items: Vec<TransferItem>,
        source: Arc<dyn TransferSource>,
        observer: Option<Arc<dyn TransferItemObserver>>,
    ) -> Result<Transfer> {
        self.inner.ensure_running()?;
        self.inner.send_streams(device_id, items, source, observer).await
    }

    /// Where received files go. `None`: the built-in writer into `receive_dir`.
    pub fn set_transfer_writer(&self, writer: Option<Arc<dyn TransferWriter>>) {
        self.inner.set_transfer_writer(writer)
    }

    pub async fn accept_transfer(&self, id: &str) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.accept_transfer(id).await
    }

    pub async fn decline_transfer(&self, id: &str) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.decline_transfer(id).await
    }

    /// Cancels from either side, at any time. A finished transfer is left as it is.
    pub async fn cancel_transfer(&self, id: &str) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.cancel_transfer(id).await
    }

    /// Active and recent transfers, newest first.
    pub fn list_transfers(&self) -> Vec<Transfer> {
        self.inner.list_transfers()
    }

    /// Forgets finished transfers (done, failed, cancelled, declined). Returns how many.
    pub fn clear_finished_transfers(&self) -> u32 {
        self.inner.clear_finished_transfers()
    }

    pub fn get_file_settings(&self) -> FileSettings {
        self.inner.get_file_settings()
    }

    pub fn update_file_settings(&self, patch: FileSettingsPatch) -> Result<FileSettings> {
        self.inner.update_file_settings(&patch)
    }

    /// Sends a URL or a short text (at most 64 KiB).
    pub async fn send_link(&self, device_id: &str, text: &str) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.send_link(device_id, text).await
    }

    // ---------------------------------------------------------------- phase 2: ring

    pub async fn ring(&self, device_id: &str) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.ring(device_id, true).await
    }

    pub async fn stop_ring(&self, device_id: &str) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.ring(device_id, false).await
    }

    /// This device stopped ringing locally (the user silenced it): tells the device that asked
    /// (`device_id`), or every device that asked (`None`), which then sees
    /// `ring_state_changed {ringing: false}`.
    pub async fn ring_ended(&self, device_id: Option<&str>) -> Result<()> {
        self.inner.ensure_running()?;
        self.inner.ring_ended(device_id).await
    }

    /// Test hook: closes every connection abruptly, as a network loss would. The connection
    /// manager reconnects by itself.
    #[doc(hidden)]
    pub fn drop_connections_for_test(&self) {
        for s in self.inner.live_sessions() {
            s.conn.close(iroh::endpoint::VarInt::from_u32(0), b"test: connection dropped");
        }
    }

    /// Number of live sessions to a device (tests and diagnostics).
    #[doc(hidden)]
    pub fn session_count(&self, device_id: &str) -> usize {
        self.inner.session_count(device_id)
    }
}

/// When `paired_changed` last went out, and whether an address change is waiting for the rate
/// limit to allow one.
#[derive(Default)]
pub(crate) struct AddrEmit {
    pub last: Option<std::time::Instant>,
    pub pending: bool,
}

impl Inner {
    pub fn ensure_running(&self) -> Result<()> {
        if self.running.load(Ordering::SeqCst) { Ok(()) } else { Err(CoreError::Stopped) }
    }

    pub fn net(&self) -> Result<Arc<Net>> {
        self.net.read().unwrap().clone().ok_or(CoreError::Stopped)
    }

    pub fn id_hex(&self) -> String {
        self.id.to_string()
    }

    pub fn device_name(&self) -> String {
        self.settings.lock().unwrap().get().device_name
    }

    pub fn self_info(&self) -> SelfInfo {
        SelfInfo {
            id: self.id_hex(),
            name: self.device_name(),
            device_type: self.device_type,
            platform: Platform::current(),
            app_version: self.app_version.clone(),
            status: self.status.current(),
            capabilities: self.own_caps.clone(),
        }
    }

    pub fn is_trusted(&self, id: &EndpointId) -> bool {
        self.trust.lock().unwrap().contains(&id.to_string())
    }

    pub fn emit_paired(&self) {
        // Records the addresses it carries as the ones the shell now holds.
        let list = self.paired_snapshot(true);
        let mut at = self.addr_emit.lock().unwrap();
        at.last = Some(std::time::Instant::now());
        at.pending = false;
        self.ev.emit(HubEvent::PairedChanged(list));
    }

    /// Sends `nearby_changed`, unless the list is the one last sent.
    pub fn emit_nearby(&self) {
        let list = self.nearby_list();
        let mut sent = self.nearby_sent.lock().unwrap();
        if sent.as_ref() == Some(&list) {
            return;
        }
        *sent = Some(list.clone());
        self.ev.emit(HubEvent::NearbyChanged(list));
    }

    pub fn emit_self(&self) {
        self.ev.emit(HubEvent::SelfChanged(self.self_info()));
    }

    /// Binds a new endpoint with the current settings and starts its tasks.
    async fn start_network(self: &Arc<Self>) -> Result<()> {
        let (local_only, last_port, name) = {
            let s = self.settings.lock().unwrap();
            (s.get().local_network_only, s.last_port(), s.get().device_name)
        };
        let port = if self.config_port != 0 { self.config_port } else { last_port };
        let ep = net::bind(&self.secret, local_only, port, net::advert(self.device_type, &name)).await?;
        let net = Arc::new(Net::new(ep, local_only, self.mdns_service.clone()));
        let bound = net.bound_port();
        if let Err(e) = self.settings.lock().unwrap().set_last_port(bound) {
            self.ev.warn(format!("could not save the port: {e:#}"));
        }
        *self.net.write().unwrap() = Some(net.clone());
        self.ev.info(format!(
            "endpoint bound {:?}, local_network_only={local_only}",
            net.ep.bound_sockets()
        ));
        self.rebuild_mdns(&net, "start")?;
        net.add_task(tokio::spawn(self.clone().accept_loop(net.clone())));
        net.add_task(tokio::spawn(self.clone().watch_lan(net.clone())));
        net.add_task(tokio::spawn(self.clone().watch_discovery(net.clone())));
        Ok(())
    }

    /// Replaces the endpoint (used when local-network-only mode changes).
    pub async fn restart_network(self: &Arc<Self>) -> Result<()> {
        let _guard = self.restart_lock.lock().await;
        self.ev.info("restarting the network endpoint");
        self.close_all_sessions("network restart").await;
        let old = self.net.write().unwrap().take();
        if let Some(old) = old {
            old.abort_tasks();
            let _ = tokio::time::timeout(Duration::from_secs(3), old.ep.close()).await;
        }
        self.nearby.lock().unwrap().clear();
        self.emit_nearby();
        self.note_all_addresses_changed();
        self.start_network().await?;
        self.trigger_all_dials(true);
        Ok(())
    }

    async fn update_settings(self: Arc<Self>, mut patch: SettingsPatch) -> Result<Settings> {
        if let Some(n) = &patch.device_name {
            patch.device_name = Some(validate_name(n).map_err(CoreError::InvalidArgument)?);
        }
        let (before, after) = {
            let mut s = self.settings.lock().unwrap();
            let before = s.get();
            let after = s.apply(&patch).map_err(CoreError::storage)?;
            (before, after)
        };
        if before.device_name != after.device_name {
            self.ev.info(format!("device name changed to '{}'", after.device_name));
            if let Ok(net) = self.net() {
                net.ep.set_user_data_for_address_lookup(Some(net::advert(self.device_type, &after.device_name)));
            }
            self.send_hello_to_all().await;
            self.emit_self();
        }
        if before.local_network_only != after.local_network_only {
            self.ev.info(format!("local_network_only is now {}", after.local_network_only));
            self.restart_network().await?;
        }
        Ok(after)
    }

    async fn shutdown(&self) {
        if !self.running.swap(false, Ordering::SeqCst) {
            return;
        }
        self.ev.info("stopping: closing sessions");
        for t in self.tasks.lock().unwrap().drain(..) {
            t.abort();
        }
        self.close_all_sessions("stopping").await;
        let net = self.net.write().unwrap().take();
        if let Some(net) = net {
            net.abort_tasks();
            let _ = tokio::time::timeout(Duration::from_secs(3), net.ep.close()).await;
        }
        self.ev.info("stopped");
    }
}
