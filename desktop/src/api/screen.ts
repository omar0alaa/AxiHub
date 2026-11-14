/**
 * Android screens (phase 3): what the shell offers for viewing and controlling Android devices with
 * the bundled scrcpy and adb. Not part of the core's contract: the shell owns adb and scrcpy
 * (src-tauri/src/screen/). These types mirror src-tauri/src/screen/view.rs field for field.
 *
 * Inside the app this is `TauriScreen`. With the mock hub it is `MockScreen` (src/api/mock/MockScreen.ts),
 * which simulates every state a real device goes through.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { toHubError, type DeviceId, type Unsubscribe } from "./contract";

export type InputMode = "touch" | "mouse";
export type ConnKind = "usb" | "wireless";
/** How to suggest connecting a device that is not reachable over adb. */
export type Route = "wireless" | "cable" | "either";
/** How an adb device was matched to a paired device. */
export type MatchSource = "file" | "manual" | "remembered" | "ip";
export type AdbState = "online" | "unauthorized" | "offline" | "no_permissions" | "other";

export type ToolsView =
  | { state: "unsupported"; message: string }
  | { state: "checking" }
  | { state: "missing" }
  | { state: "fetching"; stage: "downloading" | "verifying" | "extracting"; received: number; total: number | null }
  | { state: "ready"; version: string; dir: string }
  | { state: "failed"; message: string };

export type AdbView =
  | { state: "off" }
  | { state: "starting"; port: number }
  /** `shared`: port 5037, the computer's common adb server. `started_by_app`: AxiHub stops it when it quits. */
  | { state: "running"; port: number; shared: boolean; started_by_app: boolean; build: string | null }
  /** Another adb with a different protocol version holds the port; it was left alone. */
  | { state: "conflict"; port: number; running: number; bundled: number; message: string }
  | { state: "failed"; port: number; message: string };

export interface ScreenSettings {
  /** "shared": port 5037 with the computer's other Android tools (default). "own": AxiHub's own server on 5038. */
  adb_server: "shared" | "own";
  /** Start a device's clipboard worker as soon as it is reachable over adb. */
  worker_autostart: boolean;
}

/** A connected adb device that is not known to be any paired device. */
export interface Candidate {
  serial: string;
  label: string;
  connection: ConnKind;
  state: AdbState;
  /** Online, so the user can say which device it is. */
  assignable: boolean;
  summary: string | null;
  action: string | null;
}

export type Readiness =
  | { state: "unsupported" }
  | { state: "no_tools" }
  | { state: "starting" }
  | { state: "adb_problem" }
  | { state: "not_connected"; route: Route; candidates: Candidate[] }
  | { state: "unauthorized"; connection: ConnKind; action: string }
  | { state: "problem"; connection: ConnKind; summary: string; action: string }
  | { state: "ready"; connection: ConnKind };

export type IdentityStatus =
  | { status: "not_checked" }
  | { status: "found" }
  | { status: "matched_by_ip" }
  | { status: "app_not_installed" }
  | { status: "file_missing" }
  | { status: "unreadable"; detail: string }
  | { status: "invalid"; detail: string }
  | { status: "no_match" };

export interface AdbDevice {
  serial: string;
  label: string;
  connection: ConnKind;
  state: AdbState;
  android_version: string | null;
  api_level: number | null;
  matched: DeviceId | null;
  match_source: MatchSource | null;
  identity: IdentityStatus;
  problem: { summary: string; action: string } | null;
}

export interface SessionIssue {
  severity: "warning" | "error";
  message: string;
  hint: string | null;
  raw: string;
}

export type SessionPhase = "starting" | "running" | "switching" | "stopping" | "ended";

export interface SessionView {
  id: number;
  phase: SessionPhase;
  input_mode: InputMode;
  window_open: boolean;
  audio: boolean;
  turn_screen_off: boolean;
  switching_to: InputMode | null;
  /** Restarting to apply a changed option. */
  restarting: boolean;
  issues: SessionIssue[];
  started_at: number;
}

export type EndReason = "stopped_by_caller" | "window_closed" | "device_disconnected" | "start_failed" | "crashed" | "killed" | "switch_failed";

export interface EndView {
  reason: EndReason;
  message: string;
  at: number;
}

export type WorkerState =
  | { state: "unknown" }
  | { state: "checking" }
  | { state: "running" }
  | { state: "not_running" }
  | { state: "starting" }
  | { state: "stopping" }
  /** The app is missing, or the installed app has no worker. */
  | { state: "unavailable"; message: string; app_version: string | null }
  | { state: "error"; message: string };

export type WorkerView = WorkerState & { checked_at: number | null };

export type GrantOutcome =
  | { outcome: "granted" }
  | { outcome: "needs_developer_option"; message: string }
  | { outcome: "app_not_installed"; message: string }
  | { outcome: "permission_not_declared"; message: string }
  | { outcome: "failed"; message: string };

export interface WirelessView {
  /**
   * "unsupported": the device has no wireless debugging at all (HarmonyOS, or Android before 11), so it
   * is neither on nor off; `reason` says which. Never shown as "off".
   */
  debugging: "enabled" | "disabled" | "unsupported" | "unknown";
  /** The library's sentence for "unsupported"; null otherwise. */
  reason: string | null;
  /** Whether the AxiHub app may switch wireless debugging back on by itself. null: unknown. */
  granted: boolean | null;
  last_grant: GrantOutcome | null;
}

export interface DeviceFacts {
  manufacturer: string | null;
  model: string | null;
  android_version: string | null;
  api_level: number | null;
  /** HarmonyOS: no wireless debugging. null until checked. */
  harmony: boolean | null;
  wireless_seen: boolean;
  usb_seen: boolean;
}

/** One paired Android device. */
export interface DeviceScreen {
  readiness: Readiness;
  serial: string | null;
  connection: ConnKind | null;
  match_source: MatchSource | null;
  label: string | null;
  facts: DeviceFacts | null;
  prefs: { input_mode: InputMode; audio: boolean; turn_screen_off: boolean };
  session: SessionView | null;
  last_end: EndView | null;
  worker: WorkerView;
  wireless: WirelessView | null;
}

export interface ScreenSnapshot {
  tools: ToolsView;
  adb: AdbView;
  settings: ScreenSettings;
  adb_devices: AdbDevice[];
  /** By paired device ID, Android devices only. */
  devices: Record<DeviceId, DeviceScreen>;
  /** Debug builds: sessions opened from the Platform checks page, keyed `adb:<serial>`. */
  test_sessions: Record<string, SessionView>;
}

export interface ScreenNotice {
  kind: "worker_offer" | "worker_started" | "worker_failed" | "session_ended";
  device_id: DeviceId;
  message: string;
}

export interface WirelessService {
  name: string;
  kind: "connect" | "pairing";
  address: string;
  host: string;
  port: number;
}

export interface SwitchReport {
  from: InputMode;
  to: InputMode;
  window_ready_ms: number;
  old_closed_ms: number;
  total_ms: number;
}

export type WorkerStart =
  | { outcome: "started"; pids: number[] }
  | { outcome: "already_running"; pids: number[] }
  | { outcome: "app_not_installed"; message: string }
  | { outcome: "did_not_start"; message: string; app_version: string | null };

export interface ScreenApi {
  readonly kind: "mock" | "tauri";
  state(): Promise<ScreenSnapshot>;
  /** Downloads, verifies and unpacks the tools; progress arrives in the snapshot. */
  fetchTools(): Promise<void>;
  updateSettings(patch: Partial<ScreenSettings>): Promise<ScreenSnapshot>;
  /** Only with the user's consent: stops the other adb server on the port and starts the bundled one. */
  replaceAdbServer(): Promise<void>;
  discover(): Promise<WirelessService[]>;
  pair(address: string, code: string): Promise<{ message: string; connected: string | null }>;
  connect(address: string): Promise<{ address: string; already_connected: boolean }>;
  /** The user says which paired device a connected adb device is. */
  assign(deviceId: DeviceId, serial: string): Promise<void>;
  forget(deviceId: DeviceId): Promise<void>;
  start(deviceId: DeviceId): Promise<void>;
  stop(deviceId: DeviceId): Promise<void>;
  setInputMode(deviceId: DeviceId, mode: InputMode): Promise<SwitchReport | null>;
  setOptions(deviceId: DeviceId, options: { audio?: boolean; turn_screen_off?: boolean }): Promise<void>;
  showWindow(deviceId: DeviceId): Promise<void>;
  workerStart(deviceId: DeviceId): Promise<WorkerStart>;
  workerStop(deviceId: DeviceId): Promise<void>;
  /** true: running, false: not running, null: could not tell. */
  workerCheck(deviceId: DeviceId): Promise<boolean | null>;
  wirelessCheck(deviceId: DeviceId): Promise<WirelessView>;
  /** Changes a permission on the device: only on the user's request. */
  wirelessGrant(deviceId: DeviceId): Promise<GrantOutcome>;
  onChanged(handler: (s: ScreenSnapshot) => void): Promise<Unsubscribe>;
  onNotice(handler: (n: ScreenNotice) => void): Promise<Unsubscribe>;
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    throw toHubError(err, `The app could not run "${command}".`);
  }
}

export class TauriScreen implements ScreenApi {
  readonly kind = "tauri" as const;

  state() {
    return call<ScreenSnapshot>("screen_state");
  }
  fetchTools() {
    return call<void>("screen_fetch_tools");
  }
  updateSettings(patch: Partial<ScreenSettings>) {
    return call<ScreenSnapshot>("screen_update_settings", { patch });
  }
  replaceAdbServer() {
    return call<void>("screen_replace_adb_server");
  }
  discover() {
    return call<WirelessService[]>("screen_discover");
  }
  pair(address: string, code: string) {
    return call<{ message: string; connected: string | null }>("screen_pair", { address, code });
  }
  connect(address: string) {
    return call<{ address: string; already_connected: boolean }>("screen_connect", { address });
  }
  assign(deviceId: DeviceId, serial: string) {
    return call<void>("screen_assign", { device_id: deviceId, serial });
  }
  forget(deviceId: DeviceId) {
    return call<void>("screen_forget", { device_id: deviceId });
  }
  start(deviceId: DeviceId) {
    return call<void>("screen_start", { device_id: deviceId });
  }
  stop(deviceId: DeviceId) {
    return call<void>("screen_stop", { device_id: deviceId });
  }
  setInputMode(deviceId: DeviceId, mode: InputMode) {
    return call<SwitchReport | null>("screen_set_input_mode", { device_id: deviceId, mode });
  }
  setOptions(deviceId: DeviceId, options: { audio?: boolean; turn_screen_off?: boolean }) {
    return call<void>("screen_set_options", { device_id: deviceId, audio: options.audio ?? null, turn_screen_off: options.turn_screen_off ?? null });
  }
  showWindow(deviceId: DeviceId) {
    return call<void>("screen_show_window", { device_id: deviceId });
  }
  workerStart(deviceId: DeviceId) {
    return call<WorkerStart>("screen_worker_start", { device_id: deviceId });
  }
  workerStop(deviceId: DeviceId) {
    return call<void>("screen_worker_stop", { device_id: deviceId });
  }
  workerCheck(deviceId: DeviceId) {
    return call<boolean | null>("screen_worker_check", { device_id: deviceId });
  }
  wirelessCheck(deviceId: DeviceId) {
    return call<WirelessView>("screen_wireless_check", { device_id: deviceId });
  }
  wirelessGrant(deviceId: DeviceId) {
    return call<GrantOutcome>("screen_wireless_grant", { device_id: deviceId });
  }
  onChanged(handler: (s: ScreenSnapshot) => void) {
    return listen<ScreenSnapshot>("screen_changed", (e) => handler(e.payload));
  }
  onNotice(handler: (n: ScreenNotice) => void) {
    return listen<ScreenNotice>("screen_notice", (e) => handler(e.payload));
  }
}
