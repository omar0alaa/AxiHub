/**
 * The app contract (docs/08-app-contract.md, phase 1, and docs/09-phase2-contract.md, phase 2) as TypeScript.
 *
 * Everything here mirrors the document one to one: field names stay snake_case,
 * times are Unix milliseconds, and command and event names are the contract's own.
 * When the contract changes, change this file first; the compiler then lists every
 * place in the UI that has to follow. Last brought in line with the contract on 2026-11-14 (core 0.3.0).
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
}

export interface DeviceStatus {
  /** null when the device has no battery */
  battery_percent: number | null;
  /** on external power; null when unknown or when there is no battery */
  charging: boolean | null;
  network: NetworkKind | null;
  updated_at: number;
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
}

export interface FileSettings {
  /** default: Downloads/AxiHub */
  receive_dir: string;
  /** from paired devices (default true) */
  auto_accept: boolean;
  /** open received links at once (true) or notify (false, the default); stored by the core, acted on by the shell */
  open_links: boolean;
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
