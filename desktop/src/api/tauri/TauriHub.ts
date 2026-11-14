/**
 * The real backend: each contract command is a Tauri command of the same name,
 * and each contract event is a Tauri event of the same name.
 *
 * Arguments are sent with the contract's snake_case names. The Rust commands are
 * declared with `#[tauri::command(rename_all = "snake_case")]` so the names match
 * (Tauri's default would expect camelCase). Failed commands reject with the core's
 * `{kind, message}`, which becomes a HubError. See src-tauri/src/hub/mod.rs, and
 * src-tauri/src/phase2/commands.rs for phase 2.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  toHubError,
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

  async on<E extends HubEventName>(event: E, handler: (payload: HubEvents[E]) => void): Promise<Unsubscribe> {
    return listen<HubEvents[E]>(event, (e) => handler(e.payload));
  }
}
