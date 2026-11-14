//! The UniFFI surface, for Android (Kotlin) and later Swift.
//!
//! `AxiHub` wraps the same `Hub` the Rust API uses, with the same types, and owns its own tokio
//! runtime. Its methods are blocking: call them from a background thread (`Dispatchers.IO`).
//! None of them waits on the user: pairing calls return the session at once and report
//! progress as events.
//!
//! Events arrive through `HubListener.on_events` on one dedicated thread, in batches: everything
//! queued since the last call. Within a batch, only the last `PairedChanged`, `NearbyChanged`
//! and `SelfChanged` are kept (each carries the full list); `PairingChanged` and `Log` events
//! are all delivered, in order. Right after start the listener receives the current self, paired
//! and nearby state.

use std::{
    sync::{Arc, Mutex},
    thread::JoinHandle,
};

use tokio::sync::{Notify, broadcast::error::TryRecvError};

use crate::{
    error::{CoreError, Result},
    files::{TransferItemObserver, TransferSource, TransferWriter},
    hub::{Hub, StartOptions},
    status::StatusProvider,
    storage::secret_store::SecretStore,
    types::*,
};

/// Implemented by the app. Called from one dedicated thread, never concurrently. It should
/// return quickly (hand work to the UI thread or a coroutine).
#[uniffi::export(foreign)]
pub trait HubListener: Send + Sync {
    fn on_events(&self, events: Vec<HubEvent>);
}

#[derive(uniffi::Object)]
pub struct AxiHub {
    rt: Mutex<Option<tokio::runtime::Runtime>>,
    handle: tokio::runtime::Handle,
    hub: Hub,
    stop_events: Arc<Notify>,
    event_thread: Mutex<Option<JoinHandle<()>>>,
}

impl AxiHub {
    fn block_on<F: std::future::Future>(&self, f: F) -> Result<F::Output> {
        if self.rt.lock().unwrap().is_none() {
            return Err(CoreError::Stopped);
        }
        Ok(self.handle.block_on(f))
    }
}

#[uniffi::export]
impl AxiHub {
    /// Starts the core. `secret_store`: the platform's protected key storage (Android Keystore);
    /// `None` uses the built-in default, which on Android is the INSECURE plain-file fallback.
    /// `status_provider`: battery, charging and network; `None` uses the built-in provider.
    ///
    /// On Android, call `NativeInit.installContext(context)` (see `android.rs`) before this.
    #[uniffi::constructor]
    pub fn start(
        config: HubConfig,
        listener: Arc<dyn HubListener>,
        secret_store: Option<Arc<dyn SecretStore>>,
        status_provider: Option<Arc<dyn StatusProvider>>,
    ) -> Result<Arc<Self>> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("axihub-rt")
            .enable_all()
            .build()
            .map_err(|e| CoreError::Failed(format!("tokio runtime: {e}")))?;
        let handle = rt.handle().clone();
        let options = StartOptions { secret_store, status_provider, ..Default::default() };
        let hub = match rt.block_on(Hub::start(config, options)) {
            Ok(h) => h,
            Err(e) => {
                rt.shutdown_background();
                return Err(e);
            }
        };
        let stop_events = Arc::new(Notify::new());
        let thread = spawn_event_thread(hub.clone(), listener, stop_events.clone())?;
        Ok(Arc::new(AxiHub {
            rt: Mutex::new(Some(rt)),
            handle,
            hub,
            stop_events,
            event_thread: Mutex::new(Some(thread)),
        }))
    }

    /// Closes every connection gracefully and stops the core. Safe to call twice. After this,
    /// commands return `CoreError.Stopped`.
    pub fn stop(&self) {
        let rt = self.rt.lock().unwrap().take();
        if let Some(rt) = rt {
            rt.block_on(self.hub.shutdown());
            rt.shutdown_timeout(std::time::Duration::from_secs(2));
        }
        self.stop_events.notify_one();
        if let Some(t) = self.event_thread.lock().unwrap().take()
            && t.thread().id() != std::thread::current().id()
        {
            let _ = t.join();
        }
    }

    pub fn is_running(&self) -> bool {
        self.rt.lock().unwrap().is_some() && self.hub.is_running()
    }

    pub fn get_self(&self) -> SelfInfo {
        self.hub.get_self()
    }

    pub fn list_paired(&self) -> Vec<PairedDevice> {
        self.hub.list_paired()
    }

    pub fn list_nearby(&self) -> Vec<NearbyDevice> {
        self.hub.list_nearby()
    }

    pub fn set_pairing_open(&self, open: bool) {
        self.hub.set_pairing_open(open)
    }

    pub fn pair_with_nearby(&self, device_id: String) -> Result<PairingSession> {
        self.block_on(self.hub.pair_with_nearby(&device_id))?
    }

    pub fn create_pairing_offer(&self) -> Result<PairingOffer> {
        self.hub.create_pairing_offer()
    }

    pub fn cancel_pairing_offer(&self) {
        self.hub.cancel_pairing_offer()
    }

    pub fn accept_pairing_token(&self, token: String) -> Result<PairingSession> {
        self.block_on(self.hub.accept_pairing_token(&token))?
    }

    pub fn confirm_pairing(&self, session_id: String, accept: bool) -> Result<()> {
        self.hub.confirm_pairing(&session_id, accept)
    }

    pub fn cancel_pairing(&self, session_id: String) -> Result<()> {
        self.hub.cancel_pairing(&session_id)
    }

    pub fn list_pairing_sessions(&self) -> Vec<PairingSession> {
        self.hub.list_pairing_sessions()
    }

    pub fn get_pairing_open(&self) -> bool {
        self.hub.get_pairing_open()
    }

    pub fn unpair(&self, device_id: String) -> Result<()> {
        self.block_on(self.hub.unpair(&device_id))?
    }

    pub fn set_capability_enabled(&self, device_id: String, capability_id: String, enabled: bool) -> Result<()> {
        self.hub.set_capability_enabled(&device_id, &capability_id, enabled)
    }

    /// Blocks up to about 30 s when the device has to be dialled first.
    pub fn ping(&self, device_id: String) -> Result<PingResult> {
        self.block_on(self.hub.ping(&device_id))?
    }

    pub fn get_settings(&self) -> Settings {
        self.hub.get_settings()
    }

    pub fn update_settings(&self, patch: SettingsPatch) -> Result<Settings> {
        self.block_on(self.hub.update_settings(patch))?
    }

    pub fn export_logs(&self) -> Result<String> {
        self.hub.export_logs()
    }

    /// Call from a ConnectivityManager callback on every change of the default network:
    /// iroh cannot see network changes from native code on Android.
    pub fn network_changed(&self) {
        let _ = self.block_on(self.hub.network_changed());
    }

    /// Rebuilds local discovery from scratch and redials paired devices (a remedy the user can
    /// reach from the settings). The core also does this by itself when its self-check finds
    /// that discovery stopped sending.
    pub fn restart_discovery(&self) -> Result<()> {
        self.block_on(self.hub.restart_discovery())?
    }

    /// Feeds in a device found by NsdManager (`_axihub0._udp`): the service name, the TXT
    /// attribute `user-data`, and the resolved "ip:port" addresses.
    pub fn add_nearby_hint(&self, instance: String, user_data: String, addrs: Vec<String>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.add_nearby_hint(&instance, &user_data, &addrs)
    }

    /// Battery, charging or network may have changed: read the `StatusProvider` now.
    pub fn status_changed(&self) {
        self.hub.status_changed()
    }

    /// The last `max` buffered log entries; 0 means all (up to 5000).
    pub fn recent_logs(&self, max: u32) -> Vec<LogEntry> {
        self.hub.recent_logs(max as usize)
    }

    pub fn local_addrs(&self) -> Vec<String> {
        self.hub.local_addrs()
    }

    // ---------------------------------------------------------------- phase 2: clipboard

    /// The local clipboard changed. Returns at once.
    /// `content` may be null only when `sensitive` is true.
    pub fn clipboard_local_changed(&self, content: Option<ClipboardContent>, sensitive: bool) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.clipboard_local_changed(content, sensitive)
    }

    /// Sends the current local clipboard to one device, or to all when `device_id` is null.
    pub fn send_clipboard(&self, device_id: Option<String>) -> Result<()> {
        self.block_on(self.hub.send_clipboard(device_id.as_deref()))?
    }

    pub fn get_clipboard_settings(&self) -> ClipboardSettings {
        self.hub.get_clipboard_settings()
    }

    pub fn update_clipboard_settings(&self, patch: ClipboardSettingsPatch) -> Result<ClipboardSettings> {
        self.hub.update_clipboard_settings(patch)
    }

    pub fn get_last_clipboard(&self) -> Option<ClipboardContent> {
        self.hub.get_last_clipboard()
    }

    // ---------------------------------------------------------------- phase 2: notifications

    /// A notification was posted or updated here (the notification listener). Needs
    /// `HubConfig.notificationSource = true`.
    pub fn notification_posted(&self, notification: PostedNotification) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.notification_posted(notification)
    }

    pub fn notification_removed(&self, key: String) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.notification_removed(&key)
    }

    pub fn list_notification_apps(&self) -> Result<Vec<NotificationApp>> {
        self.hub.list_notification_apps()
    }

    pub fn set_notification_app_mode(&self, app_id: String, mode: NotificationAppMode) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.set_notification_app_mode(&app_id, mode)
    }

    pub fn list_notifications(
        &self,
        source: String,
        state: NotificationListState,
        before_seq: Option<u64>,
        limit: u32,
        query: Option<String>,
        app_id: Option<String>,
    ) -> Result<Vec<NotificationItem>> {
        self.hub.list_notifications(&source, state, before_seq, limit, query.as_deref(), app_id.as_deref())
    }

    /// Fails with `Unreachable` when the source is offline.
    pub fn notification_action(&self, source: String, key: String, action_id: String, text: Option<String>) -> Result<()> {
        self.block_on(self.hub.notification_action(&source, &key, &action_id, text))?
    }

    pub fn notification_dismiss(&self, source: String, key: String) -> Result<()> {
        self.block_on(self.hub.notification_dismiss(&source, &key))?
    }

    pub fn get_notification_icon(&self, hash: String) -> Result<Option<String>> {
        let _guard = self.handle.enter();
        self.hub.get_notification_icon(&hash)
    }

    pub fn get_notification_icon_png(&self, hash: String) -> Result<Option<Vec<u8>>> {
        let _guard = self.handle.enter();
        self.hub.get_notification_icon_png(&hash)
    }

    pub fn list_notification_history_apps(&self, source: String) -> Result<Vec<HistoryApp>> {
        self.hub.list_notification_history_apps(&source)
    }

    pub fn clear_notification_history(&self, source: Option<String>) -> Result<()> {
        self.hub.clear_notification_history(source.as_deref())
    }

    pub fn get_notification_settings(&self) -> NotificationSettings {
        self.hub.get_notification_settings()
    }

    pub fn update_notification_settings(&self, patch: NotificationSettingsPatch) -> Result<NotificationSettings> {
        self.hub.update_notification_settings(patch)
    }

    // ---------------------------------------------------------------- phase 2: files, links, ring

    /// Desktop-style: files and folders by path.
    pub fn send_files(&self, device_id: String, paths: Vec<String>) -> Result<Transfer> {
        self.block_on(self.hub.send_files(&device_id, &paths))?
    }

    /// Android: items read through `source` (content URIs). `items` give each name (may contain
    /// `/`), size and MIME type; `source.read(item, offset, maxLen)` supplies the bytes.
    /// `observer` (optional) is told when the core is done reading each item, so the shell can
    /// close the file descriptor it holds for it (`TransferItemObserver`).
    #[uniffi::method(default(observer = None))]
    pub fn send_streams(
        &self,
        device_id: String,
        items: Vec<TransferItem>,
        source: Arc<dyn TransferSource>,
        observer: Option<Arc<dyn TransferItemObserver>>,
    ) -> Result<Transfer> {
        self.block_on(self.hub.send_streams_observed(&device_id, items, source, observer))?
    }

    /// Android: where received files go (for example MediaStore Downloads). Null: the built-in
    /// writer into `FileSettings.receive_dir`.
    pub fn set_transfer_writer(&self, writer: Option<Arc<dyn TransferWriter>>) {
        self.hub.set_transfer_writer(writer)
    }

    pub fn accept_transfer(&self, id: String) -> Result<()> {
        self.block_on(self.hub.accept_transfer(&id))?
    }

    pub fn decline_transfer(&self, id: String) -> Result<()> {
        self.block_on(self.hub.decline_transfer(&id))?
    }

    pub fn cancel_transfer(&self, id: String) -> Result<()> {
        self.block_on(self.hub.cancel_transfer(&id))?
    }

    pub fn list_transfers(&self) -> Vec<Transfer> {
        self.hub.list_transfers()
    }

    pub fn clear_finished_transfers(&self) -> u32 {
        self.hub.clear_finished_transfers()
    }

    pub fn get_file_settings(&self) -> FileSettings {
        self.hub.get_file_settings()
    }

    pub fn update_file_settings(&self, patch: FileSettingsPatch) -> Result<FileSettings> {
        self.hub.update_file_settings(patch)
    }

    pub fn send_link(&self, device_id: String, text: String) -> Result<()> {
        self.block_on(self.hub.send_link(&device_id, &text))?
    }

    pub fn ring(&self, device_id: String) -> Result<()> {
        self.block_on(self.hub.ring(&device_id))?
    }

    pub fn stop_ring(&self, device_id: String) -> Result<()> {
        self.block_on(self.hub.stop_ring(&device_id))?
    }

    /// This device stopped ringing locally; null: tell every device that asked.
    pub fn ring_ended(&self, device_id: Option<String>) -> Result<()> {
        self.block_on(self.hub.ring_ended(device_id.as_deref()))?
    }
}

impl Drop for AxiHub {
    fn drop(&mut self) {
        if let Some(rt) = self.rt.lock().unwrap().take() {
            rt.shutdown_background();
        }
        self.stop_events.notify_one();
    }
}

/// Version string of the core library.
#[uniffi::export]
pub fn core_version() -> String {
    format!("axihub-core {} (iroh 1.4.1, protocol axihub/0)", env!("CARGO_PKG_VERSION"))
}

fn spawn_event_thread(hub: Hub, listener: Arc<dyn HubListener>, stop: Arc<Notify>) -> Result<JoinHandle<()>> {
    let mut rx = hub.subscribe();
    std::thread::Builder::new()
        .name("axihub-events".into())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_time().build() else { return };
            let deliver = |batch: Vec<HubEvent>| {
                if batch.is_empty() {
                    return;
                }
                // A throwing listener must not end event delivery.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener.on_events(batch)));
            };
            deliver(full_state(&hub));
            loop {
                let first = rt.block_on(async {
                    tokio::select! {
                        r = rx.recv() => Some(r),
                        _ = stop.notified() => None,
                    }
                });
                let mut batch = vec![];
                match first {
                    None => return,
                    Some(Ok(ev)) => batch.push(ev),
                    Some(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => batch.extend(full_state(&hub)),
                    Some(Err(tokio::sync::broadcast::error::RecvError::Closed)) => return,
                }
                loop {
                    match rx.try_recv() {
                        Ok(ev) => batch.push(ev),
                        Err(TryRecvError::Lagged(_)) => batch.extend(full_state(&hub)),
                        Err(_) => break,
                    }
                    if batch.len() >= 256 {
                        break;
                    }
                }
                deliver(coalesce(batch));
            }
        })
        .map_err(|e| CoreError::Failed(format!("event thread: {e}")))
}

fn full_state(hub: &Hub) -> Vec<HubEvent> {
    vec![
        HubEvent::SelfChanged(hub.get_self()),
        HubEvent::PairedChanged(hub.list_paired()),
        HubEvent::NearbyChanged(hub.list_nearby()),
    ]
}

/// Keeps only the last of each full-state event, and the last `TransferChanged` of each
/// transfer; keeps every other event in order.
pub(crate) fn coalesce(batch: Vec<HubEvent>) -> Vec<HubEvent> {
    let last_of = |pred: fn(&HubEvent) -> bool| batch.iter().rposition(pred);
    let last_paired = last_of(|e| matches!(e, HubEvent::PairedChanged(_)));
    let last_nearby = last_of(|e| matches!(e, HubEvent::NearbyChanged(_)));
    let last_self = last_of(|e| matches!(e, HubEvent::SelfChanged(_)));
    let mut last_transfer = std::collections::HashMap::new();
    for (i, e) in batch.iter().enumerate() {
        if let HubEvent::TransferChanged(t) = e {
            last_transfer.insert(t.id.clone(), i);
        }
    }
    batch
        .into_iter()
        .enumerate()
        .filter(|(i, e)| match e {
            HubEvent::PairedChanged(_) => Some(*i) == last_paired,
            HubEvent::NearbyChanged(_) => Some(*i) == last_nearby,
            HubEvent::SelfChanged(_) => Some(*i) == last_self,
            HubEvent::TransferChanged(t) => last_transfer.get(&t.id) == Some(i),
            _ => true,
        })
        .map(|(_, e)| e)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalescing_keeps_the_last_full_state_and_every_other_event() {
        let log = |m: &str| HubEvent::Log(LogEntry { time: 0, level: LogLevel::Info, message: m.into() });
        let batch = vec![
            HubEvent::PairedChanged(vec![]),
            log("a"),
            HubEvent::NearbyChanged(vec![]),
            HubEvent::PairedChanged(vec![]),
            log("b"),
        ];
        let out = coalesce(batch);
        assert_eq!(out.len(), 4);
        assert!(matches!(out[0], HubEvent::Log(_)));
        assert!(matches!(out[1], HubEvent::NearbyChanged(_)));
        assert!(matches!(out[2], HubEvent::PairedChanged(_)));
        assert!(matches!(out[3], HubEvent::Log(_)));
    }
}
