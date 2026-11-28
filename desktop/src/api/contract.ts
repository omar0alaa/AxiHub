/**
 * The app contract (docs/08-app-contract.md, phase 1, docs/09-phase2-contract.md, phase 2, and
 * docs/10-phase3-contract.md, phase 3) as TypeScript.
 *
 * Everything here mirrors the document one to one: field names stay snake_case,
 * times are Unix milliseconds, and command and event names are the contract's own.
 * When the contract changes, change this file first; the compiler then lists every
 * place in the UI that has to follow. Last brought in line with the contract on 2026-11-28 (core 0.6.0).
 */

import { sentence } from "../lib/text";

// ---------------------------------------------------------------- types

/** 64 lowercase hex characters (the device's public key). */
export type DeviceId = string;
export type DeviceType = "phone" | "tablet" | "desktop" | "laptop";
export type Platform = "android" | "windows" | "linux";
export type ConnectionState = "offline" | "connecting" | "online";
export type PathKind = "direct" | "relay";
export type NetworkKind = "wifi" | "ethernet" | "cellular" | "none";

export interface SelfInfo {
  id: DeviceId;
  name: string;
  device_type: DeviceType;
  platform: Platform;
  app_version: string;
  /** this device's own status; null until it has been read for the first time */
  status: DeviceStatus | null;
  /** what this device offers to others */
  capabilities: Capability[];
  /** the maker and model the shell reported (HubConfig.model); null when unknown */
  model: string | null;
}

export interface DeviceStatus {
  /** null when the device has no battery */
  battery_percent: number | null;
  /** on external power; null when unknown or when there is no battery */
  charging: boolean | null;
  network: NetworkKind | null;
  updated_at: number;
  /** the Wi-Fi network's name when the device's platform gives it without extra permissions; null otherwise, never guessed */
  wifi_name: string | null;
}

export type CapabilityRole = "source" | "sink";

export interface Capability {
  /** e.g. "status", "clipboard" */
  id: string;
  roles: CapabilityRole[];
  version: number;
}

export interface PairedDevice {
  id: DeviceId;
  name: string;
  device_type: DeviceType;
  /** known after the first hello */
  platform: Platform | null;
  paired_at: number;
  state: ConnectionState;
  /** null unless online */
  path: PathKind | null;
  rtt_ms: number | null;
  last_seen: number | null;
  /** last received; kept while offline */
  status: DeviceStatus | null;
  /** what the other device offers (from its last hello, kept while offline) */
  capabilities: Capability[];
  /** switched off by me for this device */
  disabled_capabilities: string[];
  /**
   * IP addresses (no ports) the core currently knows for the device: those of the live connection's paths
   * (relay paths have none) and those local discovery lists for it. IPv4 before IPv6, ascending, no
   * duplicates, empty when unknown. Not the dial list. Carried by paired_changed.
   */
  addresses: string[];
  /** the device's model as its platform reports it (from the hello, kept while offline); null when unknown */
  model: string | null;
}

export interface NearbyDevice {
  id: DeviceId;
  name: string;
  device_type: DeviceType;
  /** known only for paired devices; the LAN advertisement does not carry it */
  platform: Platform | null;
  paired: boolean;
}

export type PairingStage =
  | "connecting"
  /** the user must accept or decline: with a code to compare, or (an incoming token request) without one */
  | "awaiting_confirmation"
  /** I accepted (or sent my token); the other side has not yet */
  | "waiting_for_peer"
  | "paired"
  | "declined"
  | "failed"
  | "expired"
  /** stopped on this device with cancel_pairing */
  | "cancelled";

export interface PairingPeer {
  id: DeviceId;
  name: string;
  device_type: DeviceType;
}

export interface PairingSession {
  session_id: string;
  peer: PairingPeer;
  direction: "outgoing" | "incoming";
  method: "code" | "token";
  stage: PairingStage;
  /** six digits, shown as "123 456"; code method only */
  code: string | null;
  /**
   * Why it failed or expired. A declined session carries "declined on the other device" or
   * "cancelled on the other device" here, and null when this user said no. Lower case, as the core writes it.
   */
  error: string | null;
  /** when it ends as "expired" if unfinished (90 s after it began) */
  expires_at: number;
}

export interface PairingOffer {
  /** what a QR code carries: "axihub0:<id hex>:<secret>:<expiry>:<name>" */
  token: string;
  expires_at: number;
}

export interface PingResult {
  rtt_ms: number;
  path: PathKind;
}

export interface Settings {
  device_name: string;
  /** stored by the core; the desktop shell acts on it */
  start_at_login: boolean;
  /** no relays, no internet lookup */
  local_network_only: boolean;
}

export type LogLevel = "debug" | "info" | "warn" | "error";

export interface LogEntry {
  time: number;
  level: LogLevel;
  message: string;
}

export type CoreErrorKind = "invalid_argument" | "not_found" | "unreachable" | "storage" | "stopped" | "failed";

/** The shape of every failed command: what the core's error serialises as. */
export interface CoreError {
  kind: CoreErrorKind;
  /** human-readable */
  message: string;
}

// ---------------------------------------------------------------- phase 2 types (docs/09-phase2-contract.md)

/** Capability IDs added in phase 2. Each can be switched off per device with `set_capability_enabled`. */
export const PHASE2_CAPABILITIES = ["clipboard", "notifications", "files", "link", "ring"] as const;
export type Phase2Capability = (typeof PHASE2_CAPABILITIES)[number];

export interface ClipboardContent {
  kind: "text" | "image";
  /** "text/plain", "image/png", ... */
  mime: string;
  /** for kind "text" */
  text: string | null;
  /** for kind "image": a file the receiver can read */
  data_path: string | null;
  /** bytes */
  size: number;
  /** the device where it was copied */
  origin: DeviceId;
  time: number;
}

export interface ClipboardSettings {
  /** send local copies automatically (default true) */
  auto_send: boolean;
  /** put received content on the local clipboard (default true) */
  auto_apply: boolean;
  /** default 10 MB */
  max_image_bytes: number;
}

export interface NotificationAction {
  id: string;
  label: string;
  /** true when the action takes typed text (a reply) */
  input: boolean;
}

export type NotificationState = "active" | "dismissed";

export interface NotificationItem {
  /** the device the notification belongs to */
  source: DeviceId;
  /** stable for the life of the notification on its source */
  key: string;
  /** per-source counter, increases with every change */
  seq: number;
  /** package name or desktop app ID */
  app_id: string;
  app_name: string;
  title: string;
  text: string;
  /** when it was posted on the source */
  time: number;
  /** content hash; fetch with get_notification_icon */
  icon: string | null;
  actions: NotificationAction[];
  state: NotificationState;
  dismissed_at: number | null;
}

/**
 * sync: shown on other devices and kept in history; no_history: shown on other devices, not stored anywhere
 * after dismissal; off: never leaves the source device. Set on the source; the sink only sees the effect.
 */
export type NotificationAppMode = "sync" | "no_history" | "off";

/**
 * A phone's messaging and dialler apps (`get_phone_apps`): their own notifications repeat what Messages and Calls
 * show. Each is null while unknown (not announced, a 0.4.0 phone) and while `sms` / `calls` is off for the phone.
 */
export interface PhoneApps {
  messaging_app_id: string | null;
  dialer_app_id: string | null;
}

export interface NotificationApp {
  app_id: string;
  app_name: string;
  mode: NotificationAppMode;
  last_seen: number | null;
}

/** An app in a device's stored history, with how many of its notifications are stored (active and dismissed). */
export interface HistoryApp {
  app_id: string;
  app_name: string;
  count: number;
}

export interface NotificationSettings {
  /** present other devices' notifications here (default true) */
  show_from_others: boolean;
  /** how long history is kept (default 30) */
  history_days: number;
  /** devices whose notifications are received, stored and listed but not presented here; a patch replaces the whole list */
  silent_devices: DeviceId[];
  /** other devices may change this device's app modes (list/set_remote_notification_app_mode); default true */
  allow_remote_app_modes: boolean;
}

export type NotificationListState = "active" | "all";

export interface TransferItem {
  name: string;
  size: number;
  mime: string | null;
}

export type TransferState = "offered" | "transferring" | "done" | "failed" | "cancelled" | "declined";

export interface Transfer {
  id: string;
  peer: DeviceId;
  direction: "outgoing" | "incoming";
  items: TransferItem[];
  bytes_total: number;
  bytes_done: number;
  state: TransferState;
  error: string | null;
  /** filled as incoming items complete */
  saved_paths: string[];
  started_at: number;
  /** "storage": a copy fetched from another device's files (storage_fetch) */
  origin: "send" | "storage";
}

export interface FileSettings {
  /** default: Downloads/AxiHub */
  receive_dir: string;
  /** from paired devices (default true) */
  auto_accept: boolean;
  /** open received links at once (true) or notify (false, the default); stored by the core, acted on by the shell */
  open_links: boolean;
}

// ---------------------------------------------------------------- phase 3 types (docs/10-phase3-contract.md)

/** Capability IDs added in phase 3. Each can be switched off per device with `set_capability_enabled`. */
export const PHASE3_CAPABILITIES = ["sms", "calls", "media", "storage", "screen"] as const;
export type Phase3Capability = (typeof PHASE3_CAPABILITIES)[number];

export interface NetworkHealth {
  /** "off" when local_network_only */
  relay: "off" | "connecting" | "connected" | "unreachable";
  relay_name: string | null;
  relay_latency_ms: number | null;
  discovery: "running" | "restarting" | "stopped";
  /** this device's LAN addresses that discovery announces */
  local_addresses: string[];
  updated_at: number;
}

export interface ClipboardRecord {
  device: DeviceId;
  direction: "sent" | "received";
  content: ClipboardContent;
  time: number;
}

export interface ActivityEntry {
  /** increases; newest highest */
  id: number;
  time: number;
  /** the other device, when there is one */
  device: DeviceId | null;
  kind: string;
  /** small facts for the sentence the shell writes; never content */
  detail: Record<string, string>;
}

export type SmsStatus = "received" | "sending" | "sent" | "failed";

export interface SmsMessage {
  /** the phone */
  source: DeviceId;
  id: string;
  seq: number;
  thread: string;
  /** the other party as the phone stores it (a number or a sender name) */
  address: string;
  contact_name: string | null;
  direction: "incoming" | "outgoing";
  /** for an MMS: its text part */
  body: string;
  /** MMS parts not carried (0 for SMS) */
  attachments: number;
  kind: "sms" | "mms";
  time: number;
  read: boolean;
  status: SmsStatus;
  /** SIM slot, when the phone has more than one */
  sim: number | null;
}

export interface SmsThread {
  source: DeviceId;
  thread: string;
  addresses: string[];
  contact_name: string | null;
  last: SmsMessage;
  unread: number;
  count: number;
  /** with a query: the newest message that matched (`matched` in Rust) */
  match: SmsMessage | null;
}

export type SmsSendState = "queued" | "sending" | "sent" | "failed";

export interface SmsSendRequest {
  request_id: string;
  source: DeviceId;
  address: string;
  body: string;
  sim: number | null;
  state: SmsSendState;
  error: string | null;
  /** the SmsMessage it became, once the source reports it */
  message_id: string | null;
  time: number;
}

export interface SmsSettings {
  /** present incoming messages of other devices here (default true) */
  show_from_others: boolean;
  /** 0: keep every synced message; otherwise prune older ones here */
  keep_days: number;
}

export interface SimInfo {
  slot: number;
  label: string;
}

export type CallState = "ringing" | "dialing" | "active" | "held";

export interface CallInfo {
  source: DeviceId;
  id: string;
  state: CallState;
  direction: "incoming" | "outgoing";
  /** null: hidden or unknown */
  number: string | null;
  contact_name: string | null;
  started_at: number;
  connected_at: number | null;
  sim: number | null;
  /** null when the source cannot tell */
  muted: boolean | null;
}

export interface CallRecord {
  source: DeviceId;
  id: string;
  seq: number;
  number: string | null;
  contact_name: string | null;
  kind: "incoming" | "outgoing" | "missed" | "declined";
  time: number;
  duration_s: number;
  sim: number | null;
}

export type CallAction = "answer" | "decline" | "hang_up" | "silence" | "mute" | "unmute";

export type MediaAction = "play" | "pause" | "toggle" | "next" | "previous" | "seek" | "stop";

export interface MediaSession {
  id: string;
  app_id: string;
  app_name: string;
  title: string;
  artist: string;
  album: string;
  duration_ms: number | null;
  /** at position_at; the viewer advances it by rate while playing */
  position_ms: number | null;
  position_at: number;
  rate: number;
  state: "playing" | "paused" | "stopped" | "buffering";
  /** SHA-256 hex of the picture; see get_media_art */
  art: string | null;
  actions: MediaAction[];
}

export interface MediaVolume {
  level: number;
  max: number;
  muted: boolean;
}

export interface MediaState {
  source: DeviceId;
  /** the one the device treats as current comes first */
  sessions: MediaSession[];
  volume: MediaVolume | null;
  updated_at: number;
}

export interface StorageRoot {
  id: string;
  name: string;
  kind: "internal" | "removable" | "folder";
  total: number | null;
  free: number | null;
  writable: boolean;
}

export interface StorageEntry {
  name: string;
  /** relative to the root, "/"-separated, no leading slash */
  path: string;
  dir: boolean;
  /** 0 for folders */
  size: number;
  modified: number;
  mime: string | null;
  /** storage_thumbnail can return a picture */
  thumbnail: boolean;
  duration_ms: number | null;
}

export interface StorageListing {
  root: string;
  path: string;
  entries: StorageEntry[];
  next: string | null;
}

export type StorageSort = "name" | "modified" | "size";

export interface SharedFolder {
  id: string;
  name: string;
  path: string;
  writable: boolean;
}

export interface StorageSettings {
  shared_folders: SharedFolder[];
}

export type ScreenSessionState = "requesting" | "awaiting_consent" | "starting" | "live" | "ended";

export interface ScreenSession {
  id: string;
  peer: DeviceId;
  role: "viewer" | "source";
  state: ScreenSessionState;
  /** of the video, 0 until live */
  width: number;
  height: number;
  rotation: 0 | 90 | 180 | 270;
  codec: "h264";
  audio: boolean;
  /** what the source will accept */
  control: "none" | "touch";
  /** why it ended, when not by the viewer */
  error: string | null;
  started_at: number;
}

/** What `screen_session_start` returns: the player's URL (the live-screen WebSocket) and the session. */
export interface ScreenSessionStart {
  url: string;
  stream_id: string;
  session: ScreenSession;
}

// ---------------------------------------------------------------- events

/** Event name to payload. Each payload carries the full current value. */
export interface HubEvents {
  paired_changed: PairedDevice[];
  nearby_changed: NearbyDevice[];
  pairing_changed: PairingSession;
  self_changed: SelfInfo;
  log: LogEntry;
  // Phase 2. The source-side events (notification_action_requested, notification_dismiss_requested) are
  // for a device whose own notifications are synced; the desktop is not a source in phase 2.
  /** Content arrived from another device. When `apply` is true the shell (not the UI) writes it to the clipboard. */
  clipboard_received: { from: DeviceId; content: ClipboardContent; apply: boolean };
  /**
   * `present`: the core's decision (new, not backfill, show_from_others on, source not silent); the shell
   * presents it as a system notification and withdraws it when `item.state` becomes "dismissed".
   * `stored`: the item is in this device's storage after the change; false when it was forgotten (a
   * dismissed no_history item, an app switched off), so history views drop it.
   */
  notification_changed: { item: NotificationItem; is_new: boolean; backfill: boolean; stored: boolean; present: boolean };
  /** The stored history for a device changed in bulk (backfill, clear, expiry). Views reload. */
  notification_history_changed: { source: DeviceId };
  /** Every state change, and progress at most four times a second. */
  transfer_changed: Transfer;
  /** Finished transfers were removed from the core's list (clear_finished_transfers, or the oldest beyond 100). The view drops these ids. Never sent with no ids. */
  transfers_cleared: { ids: string[] };
  link_received: { from: DeviceId; text: string };
  /** This device is asked to ring. The shell plays the sound; the UI offers Stop. */
  ring_requested: { from: DeviceId };
  ring_stopped: { from: DeviceId };
  /**
   * On the device that asked another to ring: whether it rings now. False after stop_ring, when the other
   * device reports it was silenced there, or when the connection to it is lost (it may still be ringing).
   */
  ring_state_changed: { device_id: DeviceId; ringing: boolean };
  // Phase 3. The source-side events (sms_send_requested, call_action_requested, media_*_requested,
  // screen_start_requested, ...) are the shell's business: the desktop is not an SMS, calls or screen
  // source, and its media source half lives in the shell.
  network_health_changed: NetworkHealth;
  clipboard_exchanged: ClipboardRecord;
  remote_notification_apps_changed: { source: DeviceId };
  /** Only on a real change of `get_phone_apps`. */
  phone_apps_changed: { source: DeviceId };
  activity_added: ActivityEntry;
  /** `present`: new, live, incoming, unread, at most an hour old and show_from_others: announce it. */
  sms_changed: { item: SmsMessage; is_new: boolean; backfill: boolean; present: boolean };
  sms_removed: { source: DeviceId; ids: string[] };
  /** Bulk change (a backfill, an import, clearing, pruning, marking read here): views reload. */
  sms_history_changed: { source: DeviceId };
  sms_send_changed: SmsSendRequest;
  /** `ring` is true once, when a new incoming call starts ringing. An empty list when the source disconnects. */
  calls_changed: { source: DeviceId; calls: CallInfo[]; ring: boolean };
  call_history_changed: { source: DeviceId };
  /** Empty `sessions` when nothing plays or the source disconnects. */
  media_changed: MediaState;
  /** The contract's `screen_changed`, under the shell's name (`screen_changed` is the Android screen feature's own event). */
  screen_session_changed: ScreenSession;
}

export type HubEventName = keyof HubEvents;
export type Unsubscribe = () => void;

export const HUB_EVENTS = [
  "paired_changed",
  "nearby_changed",
  "pairing_changed",
  "self_changed",
  "log",
  "clipboard_received",
  "notification_changed",
  "notification_history_changed",
  "transfer_changed",
  "transfers_cleared",
  "link_received",
  "ring_requested",
  "ring_stopped",
  "ring_state_changed",
  "network_health_changed",
  "clipboard_exchanged",
  "remote_notification_apps_changed",
  "phone_apps_changed",
  "activity_added",
  "sms_changed",
  "sms_removed",
  "sms_history_changed",
  "sms_send_changed",
  "calls_changed",
  "call_history_changed",
  "media_changed",
  "screen_session_changed",
] as const satisfies readonly HubEventName[];

// ---------------------------------------------------------------- commands

/**
 * Every command in the contract. Method names are the contract's command names,
 * so a call site reads the same as the document. Each returns a promise that
 * rejects with a {@link HubError} carrying the core's error kind and a human-readable message.
 */
export interface HubApi {
  /** Which implementation this is. The UI marks mock data wherever it is active. */
  readonly kind: "mock" | "tauri";

  get_self(): Promise<SelfInfo>;
  list_paired(): Promise<PairedDevice[]>;
  /** Devices on the local network, paired or not. */
  list_nearby(): Promise<NearbyDevice[]>;
  /** Incoming confirmation-code requests are considered only while this is true. Token requests are governed by the offer. */
  set_pairing_open(open: boolean): Promise<void>;
  /** The current flag (false at start), for a UI that reloads. */
  get_pairing_open(): Promise<boolean>;
  /** Starts pairing by confirmation code. Returns at once, in stage "connecting". */
  pair_with_nearby(device_id: DeviceId): Promise<PairingSession>;
  /** For display as a QR code or text. Valid for two minutes, single use; replaces any earlier offer. */
  create_pairing_offer(): Promise<PairingOffer>;
  cancel_pairing_offer(): Promise<void>;
  /** Scanned or pasted from another device's offer. A malformed or expired token is an "invalid_argument" error. */
  accept_pairing_token(token: string): Promise<PairingSession>;
  /** The user's answer, only in stage "awaiting_confirmation". */
  confirm_pairing(session_id: string, accept: boolean): Promise<void>;
  /** Stops a running session of either direction; it ends as "cancelled". "not_found" if it already ended. */
  cancel_pairing(session_id: string): Promise<void>;
  /** Sessions that have not ended, oldest first, for a UI that reloads. */
  list_pairing_sessions(): Promise<PairingSession[]>;
  /** Also tells the other device: at once if connected, otherwise by one background attempt. */
  unpair(device_id: DeviceId): Promise<void>;
  set_capability_enabled(device_id: DeviceId, capability_id: string, enabled: boolean): Promise<void>;
  /** Connects first if needed (can take up to about 30 s). */
  ping(device_id: DeviceId): Promise<PingResult>;
  get_settings(): Promise<Settings>;
  /** Changing device_name updates what other devices see; changing local_network_only restarts networking. */
  update_settings(patch: Partial<Settings>): Promise<Settings>;
  /** Path of the written log file. */
  export_logs(): Promise<string>;
  /** The buffered log (up to 5000 entries), oldest first; `max` 0 means all. For a log view opened after start. */
  recent_logs(max: number): Promise<LogEntry[]>;

  // ---- Phase 2 (docs/09-phase2-contract.md). Only called when this device's own capabilities
  // (get_self) include the capability: a backend without phase 2 is never asked. The shell-only
  // commands (clipboard_local_changed, and the notification source side) are not here: the UI does
  // not call them.

  /** Sends the current local clipboard now, to one device or to all. The shell supplies the content first. */
  send_clipboard(device_id: DeviceId | null): Promise<void>;
  get_clipboard_settings(): Promise<ClipboardSettings>;
  update_clipboard_settings(patch: Partial<ClipboardSettings>): Promise<ClipboardSettings>;
  /** The most recent content synced in either direction, for display. */
  get_last_clipboard(): Promise<ClipboardContent | null>;

  /** Newest first. `state: "all"` is the history view. */
  list_notifications(
    source: DeviceId,
    state: NotificationListState,
    before_seq: number | null,
    limit: number,
    query: string | null,
    app_id: string | null,
  ): Promise<NotificationItem[]>;
  /** Fails with "unreachable" when the source is offline. */
  notification_action(source: DeviceId, key: string, action_id: string, text: string | null): Promise<void>;
  /** When the source is offline the dismissal is remembered and delivered on reconnect. */
  notification_dismiss(source: DeviceId, key: string): Promise<void>;
  /** The apps in this computer's stored copy of a device's notifications, by name, with counts: the history's app filter. */
  list_notification_history_apps(source: DeviceId): Promise<HistoryApp[]>;
  /** Path of a cached PNG (always `<data_dir>/icons/<hash>.png`), or null until it has been fetched. */
  get_notification_icon(hash: string): Promise<string | null>;
  /**
   * The icon as a URL the page can show (a `data:` URL, because the web view's content security policy
   * does not allow file paths), or null until it has been fetched. Not a contract command: the shell
   * turns `get_notification_icon_png` into it.
   */
  notification_icon_url(hash: string): Promise<string | null>;
  /** Deletes this computer's copy of dismissed notifications, of one device or all. Active ones stay. */
  clear_notification_history(source: DeviceId | null): Promise<void>;
  get_notification_settings(): Promise<NotificationSettings>;
  update_notification_settings(patch: Partial<NotificationSettings>): Promise<NotificationSettings>;

  /** Folders are sent as their files, keeping the structure. */
  send_files(device_id: DeviceId, paths: string[]): Promise<Transfer>;
  /** Only needed when auto_accept is off. */
  accept_transfer(id: string): Promise<void>;
  decline_transfer(id: string): Promise<void>;
  /** Either side, at any time. */
  cancel_transfer(id: string): Promise<void>;
  /** Active and recent, newest first. Finished ones are kept for the life of the core, at most 100. */
  list_transfers(): Promise<Transfer[]>;
  /** Forgets finished transfers; resolves to how many. No event follows: reload with list_transfers. */
  clear_finished_transfers(): Promise<number>;
  get_file_settings(): Promise<FileSettings>;
  update_file_settings(patch: Partial<FileSettings>): Promise<FileSettings>;
  /** A URL or a short piece of text. */
  send_link(device_id: DeviceId, text: string): Promise<void>;

  ring(device_id: DeviceId): Promise<void>;
  stop_ring(device_id: DeviceId): Promise<void>;

  // ---- Phase 3 (docs/10-phase3-contract.md). The source-side commands (sms_upsert, calls_set, media_set,
  // screen_accept, ...) are not here: the UI does not call them.

  get_network_health(): Promise<NetworkHealth>;
  /** The most recent content exchanged with that device in either direction (this run only). */
  get_last_clipboard_for(device_id: DeviceId): Promise<ClipboardRecord | null>;
  /** Asks the source now: "unreachable" when it is not connected, "failed" for an older core. */
  list_remote_notification_apps(source: DeviceId): Promise<NotificationApp[]>;
  /** The phone's messaging and dialler apps (kept while it is offline). */
  get_phone_apps(source: DeviceId): Promise<PhoneApps>;
  /** "failed" when the source keeps these choices on itself (allow_remote_app_modes false). */
  set_remote_notification_app_mode(source: DeviceId, app_id: string, mode: NotificationAppMode): Promise<void>;
  /** Newest first; `limit` 0 means 100. */
  list_activity(device_id: DeviceId | null, before_id: number | null, limit: number): Promise<ActivityEntry[]>;
  clear_activity(device_id: DeviceId | null): Promise<number>;
  /** The shell's own entries (a screen shown over adb, which the core does not see). */
  add_activity(kind: string, device_id: DeviceId | null, detail: Record<string, string>): Promise<ActivityEntry>;

  /** Newest conversation first; next page: the last thread's last.time and thread. */
  list_sms_threads(source: DeviceId, before_time: number | null, before_thread: string | null, limit: number, query: string | null): Promise<SmsThread[]>;
  /** Newest first; next page: the last message's time and id. */
  list_sms(source: DeviceId, thread: string, before_time: number | null, before_id: string | null, limit: number): Promise<SmsMessage[]>;
  /** Returns at once in "queued"; "unreachable" when the phone is not connected (nothing is queued for later). */
  send_sms(source: DeviceId, address: string, body: string, sim: number | null): Promise<SmsSendRequest>;
  sms_mark_read(source: DeviceId, thread: string): Promise<void>;
  list_sms_sims(source: DeviceId): Promise<SimInfo[]>;
  clear_sms_history(source: DeviceId | null): Promise<void>;
  get_sms_settings(): Promise<SmsSettings>;
  update_sms_settings(patch: Partial<SmsSettings>): Promise<SmsSettings>;

  list_calls(source: DeviceId | null): Promise<CallInfo[]>;
  /**
   * Answer, decline, silence, mute, unmute or hang up, by the best route (a shell command over the contract's
   * call_action): through the phone line when this PC carries the phone's calls (the sound comes here), through
   * the phone's AxiHub otherwise.
   */
  call_control(source: DeviceId, call_id: string, action: CallAction): Promise<void>;
  /** Places a call on the phone, by the best route (as call_control). */
  call_dial(source: DeviceId, number: string, sim: number | null): Promise<void>;
  /** Moves a call's sound between this PC and the phone (the phone line only). */
  call_route(source: DeviceId, call_id: string, to: "pc" | "phone"): Promise<void>;
  list_call_history(source: DeviceId, before_time: number | null, before_id: string | null, limit: number, query: string | null): Promise<CallRecord[]>;

  list_media(): Promise<MediaState[]>;
  /** No confirmation: the next media_changed shows the effect. "invalid_argument" for seek without position_ms. */
  media_command(source: DeviceId, session_id: string, action: MediaAction, position_ms: number | null): Promise<void>;
  set_media_volume(source: DeviceId, level: number): Promise<void>;
  /** A URL the page can show for a picture (the asset protocol over `<data_dir>/art/`), or null until fetched. */
  media_art_url(hash: string): Promise<string | null>;

  get_storage_settings(): Promise<StorageSettings>;
  update_storage_settings(patch: Partial<StorageSettings>): Promise<StorageSettings>;
  /** "unreachable" when not connected; "failed" when the device serves nothing. */
  storage_roots(device_id: DeviceId): Promise<StorageRoot[]>;
  storage_list(device_id: DeviceId, root: string, path: string, cursor: string | null, limit: number, sort: StorageSort, descending: boolean): Promise<StorageListing>;
  /** A URL the page can show (a cached picture in `<data_dir>/thumbs/`), or null when there is none. */
  storage_thumbnail_url(device_id: DeviceId, root: string, path: string, max_px: number): Promise<string | null>;
  /** Copies here through the ordinary transfer machinery (an incoming transfer with origin "storage"). */
  storage_fetch(device_id: DeviceId, root: string, paths: string[], dest_dir: string | null): Promise<Transfer>;
  /** One file (at most 256 MiB) for a quick look: a URL the page can show, and its path. */
  storage_open(device_id: DeviceId, root: string, path: string): Promise<{ path: string; url: string }>;
  send_files_to(device_id: DeviceId, paths: string[], root: string, dir_path: string): Promise<Transfer>;

  /** Asks the device to share its screen (the screen without debugging). Returns at once in "requesting". */
  screen_session_start(device_id: DeviceId, audio: boolean): Promise<ScreenSessionStart>;
  screen_session_stop(session_id: string): Promise<void>;
  list_screen_sessions(): Promise<ScreenSession[]>;

  on<E extends HubEventName>(event: E, handler: (payload: HubEvents[E]) => void): Promise<Unsubscribe>;
}

/** The error every command rejects with. `message` is meant for the user; `kind` is the core's. */
export class HubError extends Error {
  constructor(
    message: string,
    readonly kind: CoreErrorKind = "failed",
  ) {
    super(message);
    this.name = "HubError";
  }
}

const ERROR_KINDS: readonly string[] = ["invalid_argument", "not_found", "unreachable", "storage", "stopped", "failed"];

/**
 * Turns whatever a Tauri command rejected with into a HubError: the core's `{kind, message}`, or a plain
 * string. The core writes its messages in lower case; the UI shows them as sentences.
 */
export function toHubError(err: unknown, fallback: string): HubError {
  if (err instanceof HubError) return err;
  if (typeof err === "string" && err.trim()) return new HubError(sentence(err));
  if (err && typeof err === "object" && "message" in err && typeof err.message === "string" && err.message.trim()) {
    const kind = "kind" in err && typeof err.kind === "string" && ERROR_KINDS.includes(err.kind) ? (err.kind as CoreErrorKind) : "failed";
    return new HubError(sentence(err.message), kind);
  }
  return new HubError(fallback);
}

export function errorMessage(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return "Something went wrong.";
}

// ---------------------------------------------------------------- constants

/** Pairing sessions end as "expired" this long after they began (contract). The UI reads `expires_at`; this is for the mock. */
export const PAIRING_SESSION_TIMEOUT_MS = 90_000;
/** Pairing offers are valid for this long (contract). */
export const PAIRING_OFFER_TTL_MS = 120_000;

export const TERMINAL_STAGES: readonly PairingStage[] = ["paired", "declined", "failed", "expired", "cancelled"];

export function isTerminalStage(stage: PairingStage): boolean {
  return TERMINAL_STAGES.includes(stage);
}

/** Transfers in these states will not change again. */
export const FINISHED_TRANSFER_STATES: readonly TransferState[] = ["done", "failed", "cancelled", "declined"];

export function isFinishedTransfer(state: TransferState): boolean {
  return FINISHED_TRANSFER_STATES.includes(state);
}
