/**
 * The real backend: each contract command is a Tauri command of the same name,
 * and each contract event is a Tauri event of the same name.
 *
 * Arguments are sent with the contract's snake_case names. The Rust commands are
 * declared with `#[tauri::command(rename_all = "snake_case")]` so the names match
 * (Tauri's default would expect camelCase). Failed commands reject with the core's
 * `{kind, message}`, which becomes a HubError. See src-tauri/src/hub/mod.rs, and
 * src-tauri/src/phase2/commands.rs for phase 2, src-tauri/src/phase3/commands.rs for phase 3. Files of the
 * core's data folder (thumbnails, quick-look copies, media pictures) are shown through the asset protocol.
 */
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  toHubError,
  type ActivityEntry,
  type CallAction,
  type CallInfo,
  type CallRecord,
  type ClipboardRecord,
  type MediaAction,
  type MediaState,
  type NetworkHealth,
  type NotificationApp,
  type PhoneApps,
  type NotificationAppMode,
  type ScreenSession,
  type ScreenSessionStart,
  type SimInfo,
  type SmsMessage,
  type SmsSendRequest,
  type SmsSettings,
  type SmsThread,
  type StorageListing,
  type StorageRoot,
  type StorageSettings,
  type StorageSort,
  type ClipboardContent,
  type ClipboardSettings,
  type DeviceId,
  type FileSettings,
  type HistoryApp,
  type HubApi,
  type HubEventName,
  type HubEvents,
  type LogEntry,
  type NearbyDevice,
  type NotificationItem,
  type NotificationListState,
  type NotificationSettings,
  type PairedDevice,
  type PairingOffer,
  type PairingSession,
  type PingResult,
  type SelfInfo,
  type Settings,
  type Transfer,
  type Unsubscribe,
} from "../contract";

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    // Tauri rejects with whatever the Rust side serialised: the core's `{kind, message}`,
    // or a plain string for errors Tauri itself raises (an unknown command, bad arguments).
    throw toHubError(err, `The hub could not run "${command}".`);
  }
}

export class TauriHub implements HubApi {
  readonly kind = "tauri" as const;

  get_self() {
    return call<SelfInfo>("get_self");
  }
  list_paired() {
    return call<PairedDevice[]>("list_paired");
  }
  list_nearby() {
    return call<NearbyDevice[]>("list_nearby");
  }
  set_pairing_open(open: boolean) {
    return call<void>("set_pairing_open", { open });
  }
  get_pairing_open() {
    return call<boolean>("get_pairing_open");
  }
  pair_with_nearby(device_id: DeviceId) {
    return call<PairingSession>("pair_with_nearby", { device_id });
  }
  create_pairing_offer() {
    return call<PairingOffer>("create_pairing_offer");
  }
  cancel_pairing_offer() {
    return call<void>("cancel_pairing_offer");
  }
  accept_pairing_token(token: string) {
    return call<PairingSession>("accept_pairing_token", { token });
  }
  confirm_pairing(session_id: string, accept: boolean) {
    return call<void>("confirm_pairing", { session_id, accept });
  }
  cancel_pairing(session_id: string) {
    return call<void>("cancel_pairing", { session_id });
  }
  list_pairing_sessions() {
    return call<PairingSession[]>("list_pairing_sessions");
  }
  unpair(device_id: DeviceId) {
    return call<void>("unpair", { device_id });
  }
  set_capability_enabled(device_id: DeviceId, capability_id: string, enabled: boolean) {
    return call<void>("set_capability_enabled", { device_id, capability_id, enabled });
  }
  ping(device_id: DeviceId) {
    return call<PingResult>("ping", { device_id });
  }
  get_settings() {
    return call<Settings>("get_settings");
  }
  update_settings(patch: Partial<Settings>) {
    return call<Settings>("update_settings", { patch });
  }
  export_logs() {
    return call<string>("export_logs");
  }
  recent_logs(max: number) {
    return call<LogEntry[]>("recent_logs", { max });
  }

  // ---- phase 2

  send_clipboard(device_id: DeviceId | null) {
    return call<void>("send_clipboard", { device_id });
  }
  get_clipboard_settings() {
    return call<ClipboardSettings>("get_clipboard_settings");
  }
  update_clipboard_settings(patch: Partial<ClipboardSettings>) {
    return call<ClipboardSettings>("update_clipboard_settings", { patch });
  }
  get_last_clipboard() {
    return call<ClipboardContent | null>("get_last_clipboard");
  }
  list_notifications(source: DeviceId, state: NotificationListState, before_seq: number | null, limit: number, query: string | null, app_id: string | null) {
    return call<NotificationItem[]>("list_notifications", { source, state, before_seq, limit, query, app_id });
  }
  notification_action(source: DeviceId, key: string, action_id: string, text: string | null) {
    return call<void>("notification_action", { source, key, action_id, text });
  }
  notification_dismiss(source: DeviceId, key: string) {
    return call<void>("notification_dismiss", { source, key });
  }
  list_notification_history_apps(source: DeviceId) {
    return call<HistoryApp[]>("list_notification_history_apps", { source });
  }
  get_notification_icon(hash: string) {
    return call<string | null>("get_notification_icon", { hash });
  }
  notification_icon_url(hash: string) {
    return call<string | null>("notification_icon_url", { hash });
  }
  clear_notification_history(source: DeviceId | null) {
    return call<void>("clear_notification_history", { source });
  }
  get_notification_settings() {
    return call<NotificationSettings>("get_notification_settings");
  }
  update_notification_settings(patch: Partial<NotificationSettings>) {
    return call<NotificationSettings>("update_notification_settings", { patch });
  }
  send_files(device_id: DeviceId, paths: string[]) {
    return call<Transfer>("send_files", { device_id, paths });
  }
  accept_transfer(id: string) {
    return call<void>("accept_transfer", { id });
  }
  decline_transfer(id: string) {
    return call<void>("decline_transfer", { id });
  }
  cancel_transfer(id: string) {
    return call<void>("cancel_transfer", { id });
  }
  list_transfers() {
    return call<Transfer[]>("list_transfers");
  }
  clear_finished_transfers() {
    return call<number>("clear_finished_transfers");
  }
  get_file_settings() {
    return call<FileSettings>("get_file_settings");
  }
  update_file_settings(patch: Partial<FileSettings>) {
    return call<FileSettings>("update_file_settings", { patch });
  }
  send_link(device_id: DeviceId, text: string) {
    return call<void>("send_link", { device_id, text });
  }
  ring(device_id: DeviceId) {
    return call<void>("ring", { device_id });
  }
  stop_ring(device_id: DeviceId) {
    return call<void>("stop_ring", { device_id });
  }

  // ---- phase 3

  get_network_health() {
    return call<NetworkHealth>("get_network_health");
  }
  get_last_clipboard_for(device_id: DeviceId) {
    return call<ClipboardRecord | null>("get_last_clipboard_for", { device_id });
  }
  list_remote_notification_apps(source: DeviceId) {
    return call<NotificationApp[]>("list_remote_notification_apps", { source });
  }
  get_phone_apps(source: DeviceId) {
    return call<PhoneApps>("get_phone_apps", { source });
  }
  set_remote_notification_app_mode(source: DeviceId, app_id: string, mode: NotificationAppMode) {
    return call<void>("set_remote_notification_app_mode", { source, app_id, mode });
  }
  list_activity(device_id: DeviceId | null, before_id: number | null, limit: number) {
    return call<ActivityEntry[]>("list_activity", { device_id, before_id, limit });
  }
  clear_activity(device_id: DeviceId | null) {
    return call<number>("clear_activity", { device_id });
  }
  add_activity(kind: string, device_id: DeviceId | null, detail: Record<string, string>) {
    return call<ActivityEntry>("add_activity", { kind, device_id, detail });
  }
  list_sms_threads(source: DeviceId, before_time: number | null, before_thread: string | null, limit: number, query: string | null) {
    return call<SmsThread[]>("list_sms_threads", { source, before_time, before_thread, limit, query });
  }
  list_sms(source: DeviceId, thread: string, before_time: number | null, before_id: string | null, limit: number) {
    return call<SmsMessage[]>("list_sms", { source, thread, before_time, before_id, limit });
  }
  send_sms(source: DeviceId, address: string, body: string, sim: number | null) {
    return call<SmsSendRequest>("send_sms", { source, address, body, sim });
  }
  sms_mark_read(source: DeviceId, thread: string) {
    return call<void>("sms_mark_read", { source, thread });
  }
  list_sms_sims(source: DeviceId) {
    return call<SimInfo[]>("list_sms_sims", { source });
  }
  clear_sms_history(source: DeviceId | null) {
    return call<void>("clear_sms_history", { source });
  }
  get_sms_settings() {
    return call<SmsSettings>("get_sms_settings");
  }
  update_sms_settings(patch: Partial<SmsSettings>) {
    return call<SmsSettings>("update_sms_settings", { patch });
  }
  list_calls(source: DeviceId | null) {
    return call<CallInfo[]>("list_calls", { source });
  }
  call_control(source: DeviceId, call_id: string, action: CallAction) {
    return call<void>("call_control", { source, call_id, action });
  }
  call_dial(source: DeviceId, number: string, sim: number | null) {
    return call<void>("call_dial", { source, number, sim });
  }
  call_route(source: DeviceId, call_id: string, to: "pc" | "phone") {
    return call<void>("call_route", { source, call_id, to });
  }
  list_call_history(source: DeviceId, before_time: number | null, before_id: string | null, limit: number, query: string | null) {
    return call<CallRecord[]>("list_call_history", { source, before_time, before_id, limit, query });
  }
  list_media() {
    return call<MediaState[]>("list_media");
  }
  media_command(source: DeviceId, session_id: string, action: MediaAction, position_ms: number | null) {
    return call<void>("media_command", { source, session_id, action, position_ms });
  }
  set_media_volume(source: DeviceId, level: number) {
    return call<void>("set_media_volume", { source, level: Math.round(level) });
  }
  async media_art_url(hash: string) {
    const path = await call<string | null>("get_media_art", { hash });
    return path ? convertFileSrc(path) : null;
  }
  get_storage_settings() {
    return call<StorageSettings>("get_storage_settings");
  }
  update_storage_settings(patch: Partial<StorageSettings>) {
    return call<StorageSettings>("update_storage_settings", { patch });
  }
  storage_roots(device_id: DeviceId) {
    return call<StorageRoot[]>("storage_roots", { device_id });
  }
  storage_list(device_id: DeviceId, root: string, path: string, cursor: string | null, limit: number, sort: StorageSort, descending: boolean) {
    return call<StorageListing>("storage_list", { device_id, root, path, cursor, limit, sort, descending });
  }
  async storage_thumbnail_url(device_id: DeviceId, root: string, path: string, max_px: number) {
    const file = await call<string | null>("storage_thumbnail", { device_id, root, path, max_px: Math.round(max_px) });
    return file ? convertFileSrc(file) : null;
  }
  storage_fetch(device_id: DeviceId, root: string, paths: string[], dest_dir: string | null) {
    return call<Transfer>("storage_fetch", { device_id, root, paths, dest_dir });
  }
  async storage_open(device_id: DeviceId, root: string, path: string) {
    const file = await call<string>("storage_open", { device_id, root, path });
    return { path: file, url: convertFileSrc(file) };
  }
  send_files_to(device_id: DeviceId, paths: string[], root: string, dir_path: string) {
    return call<Transfer>("send_files_to", { device_id, paths, root, dir_path });
  }
  screen_session_start(device_id: DeviceId, audio: boolean) {
    return call<ScreenSessionStart>("screen_session_start", { device_id, audio });
  }
  screen_session_stop(session_id: string) {
    return call<void>("screen_session_stop", { session_id });
  }
  list_screen_sessions() {
    return call<ScreenSession[]>("list_screen_sessions");
  }

  async on<E extends HubEventName>(event: E, handler: (payload: HubEvents[E]) => void): Promise<Unsubscribe> {
    return listen<HubEvents[E]>(event, (e) => handler(e.payload));
  }
}
