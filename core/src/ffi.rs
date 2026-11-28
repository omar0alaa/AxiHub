//! The UniFFI surface, for Android (Kotlin) and later Swift.
//!
//! `AxiHub` wraps the same `Hub` the Rust API uses, with the same types, and owns its own tokio
//! runtime. Its methods are blocking: call them from a background thread (`Dispatchers.IO`).
//! None of them waits on the user: pairing calls return the session at once and report
//! progress as events.
//!
//! Events arrive through `HubListener.on_events` on one dedicated thread, in batches: everything
//! queued since the last call. Within a batch, only the last `PairedChanged`, `NearbyChanged`,
//! `SelfChanged` and `NetworkHealthChanged` are kept (each carries the full value), and the last
//! `TransferChanged` of a transfer and `MediaChanged` of a source; every other event (`Log`,
//! `PairingChanged`, `CallsChanged`, ...) is delivered, in order. Right after start the listener
//! receives the current self, paired, nearby and network health state.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    thread::JoinHandle,
};

use tokio::sync::{Notify, broadcast::error::TryRecvError};

use crate::{
    error::{CoreError, Result},
    browse::StorageProvider,
    files::{TransferItemObserver, TransferSource, TransferWriter},
    screen::{ScreenPacketSink, ScreenSourceHandler},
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

    // ---------------------------------------------------------------- phase 3: gaps

    pub fn get_network_health(&self) -> NetworkHealth {
        self.hub.get_network_health()
    }

    pub fn get_last_clipboard_for(&self, device_id: String) -> Result<Option<ClipboardRecord>> {
        self.hub.get_last_clipboard_for(&device_id)
    }

    /// Asks the source now: blocks up to about 20 s.
    pub fn list_remote_notification_apps(&self, source: String) -> Result<Vec<NotificationApp>> {
        self.block_on(self.hub.list_remote_notification_apps(&source))?
    }

    pub fn set_remote_notification_app_mode(&self, source: String, app_id: String, mode: NotificationAppMode) -> Result<()> {
        self.block_on(self.hub.set_remote_notification_app_mode(&source, &app_id, mode))?
    }

    /// `device_id` null: every device. `limit` 0 means 100, at most 500.
    pub fn list_activity(&self, device_id: Option<String>, before_id: Option<u64>, limit: u32) -> Result<Vec<ActivityEntry>> {
        self.hub.list_activity(device_id.as_deref(), before_id, limit)
    }

    pub fn clear_activity(&self, device_id: Option<String>) -> Result<u32> {
        self.hub.clear_activity(device_id.as_deref())
    }

    pub fn add_activity(&self, kind: String, device_id: Option<String>, detail: HashMap<String, String>) -> Result<ActivityEntry> {
        self.hub.add_activity(&kind, device_id.as_deref(), detail)
    }

    // ---------------------------------------------------------------- phase 3: SMS

    /// New and changed messages of this phone (at most 500 per call). Needs
    /// `HubConfig.smsSource = true`.
    pub fn sms_upsert(&self, messages: Vec<PostedSms>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.sms_upsert(messages)
    }

    pub fn sms_removed(&self, ids: Vec<String>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.sms_removed(ids)
    }

    pub fn sms_set_info(&self, default_app_id: Option<String>, sims: Vec<SimInfo>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.sms_set_info(default_app_id, sims)
    }

    pub fn sms_send_result(&self, request_id: String, ok: bool, error: Option<String>, message_id: Option<String>) -> Result<()> {
        self.block_on(self.hub.sms_send_result(&request_id, ok, error, message_id))?
    }

    pub fn list_sms_threads(
        &self,
        source: String,
        before_time: Option<u64>,
        before_thread: Option<String>,
        limit: u32,
        query: Option<String>,
    ) -> Result<Vec<SmsThread>> {
        self.hub.list_sms_threads(&source, before_time, before_thread.as_deref(), limit, query.as_deref())
    }

    pub fn list_sms(&self, source: String, thread: String, before_time: Option<u64>, before_id: Option<String>, limit: u32) -> Result<Vec<SmsMessage>> {
        self.hub.list_sms(&source, &thread, before_time, before_id.as_deref(), limit)
    }

    /// Returns at once in state `Queued`; progress arrives as `SmsSendChanged`.
    pub fn send_sms(&self, source: String, address: String, body: String, sim: Option<u32>) -> Result<SmsSendRequest> {
        self.block_on(self.hub.send_sms(&source, &address, &body, sim))?
    }

    pub fn sms_mark_read(&self, source: String, thread: String) -> Result<()> {
        self.block_on(self.hub.sms_mark_read(&source, &thread))?
    }

    pub fn list_sms_sims(&self, source: String) -> Result<Vec<SimInfo>> {
        self.hub.list_sms_sims(&source)
    }

    pub fn get_phone_apps(&self, source: String) -> Result<PhoneApps> {
        self.hub.get_phone_apps(&source)
    }

    pub fn clear_sms_history(&self, source: Option<String>) -> Result<()> {
        self.hub.clear_sms_history(source.as_deref())
    }

    pub fn get_sms_settings(&self) -> SmsSettings {
        self.hub.get_sms_settings()
    }

    pub fn update_sms_settings(&self, patch: SmsSettingsPatch) -> Result<SmsSettings> {
        self.hub.update_sms_settings(patch)
    }

    // ---------------------------------------------------------------- phase 3: calls

    /// The full list of calls in progress (empty when none). Needs `HubConfig.callsSource = true`.
    pub fn calls_set(&self, calls: Vec<PostedCall>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.calls_set(calls)
    }

    pub fn calls_set_info(&self, dialer_app_id: Option<String>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.calls_set_info(dialer_app_id)
    }

    pub fn call_log_upsert(&self, records: Vec<PostedCallRecord>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.call_log_upsert(records)
    }

    pub fn call_log_removed(&self, ids: Vec<String>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.call_log_removed(ids)
    }

    pub fn call_request_result(&self, request_id: String, ok: bool, error: Option<String>) -> Result<()> {
        self.block_on(self.hub.call_request_result(&request_id, ok, error))?
    }

    pub fn list_calls(&self, source: Option<String>) -> Result<Vec<CallInfo>> {
        self.hub.list_calls(source.as_deref())
    }

    /// Blocks until the phone confirms, at most about 10 s.
    pub fn call_action(&self, source: String, call_id: String, action: CallAction) -> Result<()> {
        self.block_on(self.hub.call_action(&source, &call_id, action))?
    }

    /// Blocks until the phone confirms, at most about 10 s.
    pub fn dial(&self, source: String, number: String, sim: Option<u32>) -> Result<()> {
        self.block_on(self.hub.dial(&source, &number, sim))?
    }

    pub fn list_call_history(
        &self,
        source: String,
        before_time: Option<u64>,
        before_id: Option<String>,
        limit: u32,
        query: Option<String>,
    ) -> Result<Vec<CallRecord>> {
        self.hub.list_call_history(&source, before_time, before_id.as_deref(), limit, query.as_deref())
    }

    // ---------------------------------------------------------------- phase 3: media

    /// The full current state of what plays here. Needs `HubConfig.mediaSource = true`.
    pub fn media_set(&self, sessions: Vec<PostedMediaSession>, volume: Option<MediaVolume>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.media_set(sessions, volume)
    }

    pub fn media_art(&self, art_key: String, image: Vec<u8>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.media_art(&art_key, image)
    }

    pub fn list_media(&self) -> Vec<MediaState> {
        self.hub.list_media()
    }

    pub fn get_media(&self, source: String) -> Result<Option<MediaState>> {
        self.hub.get_media(&source)
    }

    pub fn media_command(&self, source: String, session_id: String, action: MediaAction, position_ms: Option<u64>) -> Result<()> {
        self.block_on(self.hub.media_command(&source, &session_id, action, position_ms))?
    }

    pub fn set_media_volume(&self, source: String, level: u32) -> Result<()> {
        self.block_on(self.hub.set_media_volume(&source, level))?
    }

    pub fn get_media_art(&self, hash: String) -> Result<Option<String>> {
        let _guard = self.handle.enter();
        self.hub.get_media_art(&hash)
    }

    pub fn get_media_art_bytes(&self, hash: String) -> Result<Option<Vec<u8>>> {
        let _guard = self.handle.enter();
        self.hub.get_media_art_bytes(&hash)
    }

    // ---------------------------------------------------------------- phase 3: storage

    /// The shell's provider over shared storage; null: nothing is served.
    pub fn set_storage_provider(&self, provider: Option<Arc<dyn StorageProvider>>) {
        let _guard = self.handle.enter();
        self.hub.set_storage_provider(provider)
    }

    pub fn get_storage_settings(&self) -> StorageSettings {
        self.hub.get_storage_settings()
    }

    pub fn update_storage_settings(&self, patch: StorageSettingsPatch) -> Result<StorageSettings> {
        let _guard = self.handle.enter();
        self.hub.update_storage_settings(patch)
    }

    pub fn storage_roots(&self, device_id: String) -> Result<Vec<StorageRoot>> {
        self.block_on(self.hub.storage_roots(&device_id))?
    }

    #[allow(clippy::too_many_arguments)]
    pub fn storage_list(
        &self,
        device_id: String,
        root: String,
        path: String,
        cursor: Option<String>,
        limit: u32,
        sort: StorageSort,
        descending: bool,
    ) -> Result<StorageListing> {
        self.block_on(self.hub.storage_list(&device_id, &root, &path, cursor.as_deref(), limit, sort, descending))?
    }

    pub fn storage_thumbnail(&self, device_id: String, root: String, path: String, max_px: u32) -> Result<Option<String>> {
        self.block_on(self.hub.storage_thumbnail(&device_id, &root, &path, max_px))?
    }

    pub fn storage_thumbnail_bytes(&self, device_id: String, root: String, path: String, max_px: u32) -> Result<Option<Vec<u8>>> {
        self.block_on(self.hub.storage_thumbnail_bytes(&device_id, &root, &path, max_px))?
    }

    pub fn storage_fetch(&self, device_id: String, root: String, paths: Vec<String>, dest_dir: Option<String>) -> Result<Transfer> {
        self.block_on(self.hub.storage_fetch(&device_id, &root, &paths, dest_dir.as_deref()))?
    }

    pub fn storage_open(&self, device_id: String, root: String, path: String) -> Result<String> {
        self.block_on(self.hub.storage_open(&device_id, &root, &path))?
    }

    pub fn send_files_to(&self, device_id: String, paths: Vec<String>, root: String, dir_path: String) -> Result<Transfer> {
        self.block_on(self.hub.send_files_to(&device_id, &paths, &root, &dir_path))?
    }

    // ---------------------------------------------------------------- phase 3: screen

    /// Returns at once in `Requesting`; packets go to `sink` on one thread per session.
    pub fn screen_start(&self, device_id: String, request: ScreenRequest, sink: Arc<dyn ScreenPacketSink>) -> Result<ScreenSession> {
        self.block_on(self.hub.screen_start(&device_id, request, sink))?
    }

    pub fn screen_stop(&self, session_id: String) -> Result<()> {
        self.block_on(self.hub.screen_stop(&session_id))?
    }

    pub fn screen_input(&self, session_id: String, events: Vec<ScreenInput>) -> Result<()> {
        self.block_on(self.hub.screen_input(&session_id, events))?
    }

    pub fn screen_request_keyframe(&self, session_id: String) -> Result<()> {
        self.block_on(self.hub.screen_request_keyframe(&session_id))?
    }

    pub fn list_screen_sessions(&self) -> Vec<ScreenSession> {
        self.hub.list_screen_sessions()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn screen_accept(
        &self,
        session_id: String,
        width: i32,
        height: i32,
        rotation: i32,
        audio: bool,
        control: ScreenControl,
        handler: Arc<dyn ScreenSourceHandler>,
    ) -> Result<()> {
        self.block_on(self.hub.screen_accept(&session_id, width, height, rotation, audio, control, handler))?
    }

    pub fn screen_decline(&self, session_id: String, reason: String) -> Result<()> {
        self.block_on(self.hub.screen_decline(&session_id, &reason))?
    }

    /// From the encoder thread: returns at once (a short lock, never the network).
    pub fn screen_push_video(&self, session_id: String, config: bool, key: bool, pts_us: i64, data: Vec<u8>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.screen_push_video(&session_id, config, key, pts_us, data)
    }

    /// From the sound thread: returns at once.
    pub fn screen_push_audio(&self, session_id: String, pts_us: i64, data: Vec<u8>) -> Result<()> {
        let _guard = self.handle.enter();
        self.hub.screen_push_audio(&session_id, pts_us, data)
    }

    pub fn screen_source_changed(&self, session_id: String, width: i32, height: i32, rotation: i32, control: ScreenControl) -> Result<()> {
        self.block_on(self.hub.screen_source_changed(&session_id, width, height, rotation, control))?
    }

    pub fn screen_end(&self, session_id: String, reason: String) -> Result<()> {
        self.block_on(self.hub.screen_end(&session_id, &reason))?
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
        HubEvent::NetworkHealthChanged(hub.get_network_health()),
    ]
}

/// Keeps only the last of each full-state event (`PairedChanged`, `NearbyChanged`,
/// `SelfChanged`, `NetworkHealthChanged`), the last `TransferChanged` of each transfer and the
/// last `MediaChanged` of each source; keeps every other event in order. `CallsChanged` is never
/// dropped: its `ring` flag is sent once.
pub(crate) fn coalesce(batch: Vec<HubEvent>) -> Vec<HubEvent> {
    let last_of = |pred: fn(&HubEvent) -> bool| batch.iter().rposition(pred);
    let last_paired = last_of(|e| matches!(e, HubEvent::PairedChanged(_)));
    let last_nearby = last_of(|e| matches!(e, HubEvent::NearbyChanged(_)));
    let last_self = last_of(|e| matches!(e, HubEvent::SelfChanged(_)));
    let last_health = last_of(|e| matches!(e, HubEvent::NetworkHealthChanged(_)));
    let mut last_transfer = HashMap::new();
    let mut last_media = HashMap::new();
    for (i, e) in batch.iter().enumerate() {
        match e {
            HubEvent::TransferChanged(t) => {
                last_transfer.insert(t.id.clone(), i);
            }
            HubEvent::MediaChanged(m) => {
                last_media.insert(m.source.clone(), i);
            }
            _ => {}
        }
    }
    batch
        .into_iter()
        .enumerate()
        .filter(|(i, e)| match e {
            HubEvent::PairedChanged(_) => Some(*i) == last_paired,
            HubEvent::NearbyChanged(_) => Some(*i) == last_nearby,
            HubEvent::SelfChanged(_) => Some(*i) == last_self,
            HubEvent::NetworkHealthChanged(_) => Some(*i) == last_health,
            HubEvent::TransferChanged(t) => last_transfer.get(&t.id) == Some(i),
            HubEvent::MediaChanged(m) => last_media.get(&m.source) == Some(i),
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

        // Media keeps the last state per source; calls are all kept (the ring flag).
        let media = |src: &str, t: u64| HubEvent::MediaChanged(MediaState { source: src.into(), sessions: vec![], volume: None, updated_at: t });
        let calls = |ring: bool| HubEvent::CallsChanged(CallsChanged { source: "a".into(), calls: vec![], ring });
        let out = coalesce(vec![media("a", 1), calls(true), media("b", 2), media("a", 3), calls(false)]);
        assert_eq!(out, vec![calls(true), media("b", 2), media("a", 3), calls(false)]);
    }
}
