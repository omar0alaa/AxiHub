/**
 * View logic for Android screens and the clipboard worker: which state a device's Screen view is in,
 * and the plain words for each. Pure, so every state can be tested without a device.
 */
import type { DeviceType, PairedDevice } from "../api/contract";
import type {
  AdbView,
  Candidate,
  ConnKind,
  DeviceFacts,
  DeviceScreen,
  EndView,
  GrantOutcome,
  InputMode,
  MatchSource,
  Route,
  ScreenSnapshot,
  SessionView,
  ToolsView,
  WirelessView,
  WorkerView,
} from "../api/screen";
import type { Availability } from "./features";

/** A device has a Screen view when it is (or may be) an Android device. */
export function isAndroidDevice(d: Pick<PairedDevice, "platform" | "device_type">): boolean {
  return d.platform === "android" || (d.platform === null && (d.device_type === "phone" || d.device_type === "tablet"));
}

/** What the Screen view shows, in the order a user meets it. */
export type ScreenPanel =
  | { kind: "loading" }
  | { kind: "unsupported"; message: string }
  | { kind: "tools"; tools: ToolsView }
  | { kind: "starting" }
  | { kind: "adb_problem"; adb: AdbView }
  | { kind: "connect"; route: Route; candidates: Candidate[]; facts: DeviceFacts | null }
  | { kind: "unauthorized"; connection: ConnKind; action: string }
  | { kind: "problem"; connection: ConnKind; summary: string; action: string }
  | { kind: "ready"; connection: ConnKind; lastEnd: EndView | null }
  | { kind: "session"; connection: ConnKind | null; session: SessionView };

export function screenPanel(snapshot: ScreenSnapshot | null, deviceId: string): ScreenPanel {
  if (!snapshot) return { kind: "loading" };
  const dev = snapshot.devices[deviceId];
  // A session that is open wins over everything: its controls must stay reachable.
  if (dev?.session && dev.session.phase !== "ended") return { kind: "session", connection: dev.connection, session: dev.session };
  const tools = snapshot.tools;
  if (tools.state === "unsupported") return { kind: "unsupported", message: tools.message };
  if (tools.state !== "ready") return { kind: "tools", tools };
  if (snapshot.adb.state === "conflict" || snapshot.adb.state === "failed") return { kind: "adb_problem", adb: snapshot.adb };
  if (!dev) return { kind: "starting" };
  const r = dev.readiness;
  switch (r.state) {
    case "unsupported":
      return { kind: "unsupported", message: "" };
    case "no_tools":
      return { kind: "tools", tools };
    case "starting":
      return { kind: "starting" };
    case "adb_problem":
      return { kind: "adb_problem", adb: snapshot.adb };
    case "not_connected":
      return { kind: "connect", route: r.route, candidates: r.candidates, facts: dev.facts };
    case "unauthorized":
      return { kind: "unauthorized", connection: r.connection, action: r.action };
    case "problem":
      return { kind: "problem", connection: r.connection, summary: r.summary, action: r.action };
    case "ready":
      return { kind: "ready", connection: r.connection, lastEnd: dev.last_end };
  }
}

// ---------------------------------------------------------------- words

export const INPUT_MODES: readonly { mode: InputMode; title: string; text: string }[] = [
  {
    mode: "touch",
    title: "Touch",
    text: "The mouse acts as a finger. Smooth, but dragging scrolls instead of selecting text.",
  },
  {
    mode: "mouse",
    title: "Mouse",
    text: "The device sees a real mouse and keyboard, so click-and-drag selects text. Can feel slightly slower.",
  },
];

export function inputModeTitle(mode: InputMode): string {
  return mode === "touch" ? "Touch" : "Mouse";
}

export function connectionLabel(c: ConnKind | null): string {
  return c === "usb" ? "USB cable" : c === "wireless" ? "Wireless debugging" : "Not connected";
}

export function matchLabel(source: MatchSource | null, deviceName: string): string {
  switch (source) {
    case "file":
      return `The AxiHub app on it says it is ${deviceName}.`;
    case "manual":
      return `You said it is ${deviceName}.`;
    case "remembered":
      return "Recognised from an earlier connection.";
    case "ip":
      return `It is on the network address ${deviceName} uses.`;
    default:
      return "";
  }
}

function mb(bytes: number): string {
  const v = bytes / (1024 * 1024);
  return `${v >= 10 ? v.toFixed(0) : v.toFixed(1)} MB`;
}

/** The tools while they download: a line of text and a fraction for the meter (null: no meter). */
export function toolsProgress(tools: ToolsView): { text: string; fraction: number | null } {
  switch (tools.state) {
    case "checking":
      return { text: "Checking the screen tools on this computer…", fraction: null };
    case "fetching":
      if (tools.stage === "verifying") return { text: "Checking the download…", fraction: 1 };
      if (tools.stage === "extracting") return { text: "Unpacking…", fraction: tools.total ? tools.received / tools.total : null };
      if (tools.total) return { text: `Downloading… ${mb(tools.received)} of ${mb(tools.total)}`, fraction: Math.min(1, tools.received / tools.total) };
      return { text: tools.received > 0 ? `Downloading… ${mb(tools.received)}` : "Starting the download…", fraction: null };
    default:
      return { text: "", fraction: null };
  }
}

export interface Problem {
  title: string;
  text: string;
}

export function adbProblem(adb: AdbView): Problem {
  if (adb.state === "conflict") {
    return {
      title: "Another Android tool is in the way",
      text: "A different version of Android’s connection tool (adb) is already running on this computer, usually started by Android Studio or another phone tool. AxiHub left it alone.",
    };
  }
  if (adb.state === "failed") {
    return {
      title: "AxiHub cannot reach Android devices right now",
      text: `The connection tool did not start: ${adb.message} AxiHub tries again every few seconds.`,
    };
  }
  return { title: "", text: "" };
}

/** What to say about how the last session ended, or null when there is nothing to say. */
export function endNote(end: EndView | null, deviceName: string): { title: string; text: string; tone: "info" | "error" } | null {
  if (!end) return null;
  switch (end.reason) {
    case "stopped_by_caller":
      return null;
    case "window_closed":
      return { title: "The screen window was closed.", text: `Open it again whenever you like; ${deviceName} stays connected.`, tone: "info" };
    case "device_disconnected":
      return { title: `${deviceName} disconnected.`, text: "The cable came out, wireless debugging switched off, or Wi-Fi dropped.", tone: "error" };
    case "start_failed":
      return { title: "The screen did not open.", text: end.message, tone: "error" };
    case "crashed":
    case "killed":
    case "switch_failed":
      return { title: "The screen closed unexpectedly.", text: end.message, tone: "error" };
  }
}

/** One line for an open session, under its title. */
export function sessionLine(s: SessionView): string {
  if (s.restarting) return "Reopening the window to apply your change…";
  if (s.switching_to) return `Switching to ${inputModeTitle(s.switching_to).toLowerCase()} mode. The window reopens in the same place.`;
  if (s.phase === "stopping") return "Closing…";
  if (!s.window_open) return "Opening the window…";
  return `In its own window, in ${inputModeTitle(s.input_mode).toLowerCase()} mode.`;
}

/** The operating system's name for a device, for instructions. */
export function systemName(facts: DeviceFacts | null): string {
  return facts?.harmony ? "HarmonyOS" : "Android";
}

export function kindWord(type: DeviceType): string {
  return type === "tablet" ? "tablet" : type === "phone" ? "phone" : "device";
}

/** How to find Developer options, for the device's kind. */
export function developerOptionsHint(type: DeviceType, facts: DeviceFacts | null): string {
  const about = `About ${kindWord(type)}`;
  return facts?.harmony
    ? `If Developer options is not in Settings > System & updates, open Settings > ${about} and tap Build number seven times.`
    : `If Developer options is not in Settings > System, open Settings > ${about} and tap Build number seven times.`;
}

export function candidateLine(c: Candidate): string {
  const via = c.connection === "usb" ? "USB cable" : "wireless debugging";
  switch (c.state) {
    case "online":
      return `${c.label}, connected by ${via}.`;
    case "unauthorized":
      return `${c.label}, connected by ${via}, waiting for you to allow this computer on it.`;
    case "offline":
      return `${c.label}, connected by ${via}, but not answering.`;
    default:
      return `${c.label}, connected by ${via}. ${c.summary ?? ""}`.trim();
  }
}

// ---------------------------------------------------------------- automatic clipboard

export interface AutoClipboard {
  /** "on": running; "off": can be started now; "busy": working on it; "cannot": not possible now. */
  state: "on" | "off" | "busy" | "cannot" | "unknown";
  text: string;
  action: "start" | "stop" | null;
}

/**
 * Whether copies made on an Android device reach this computer by themselves. That needs a small
 * helper (the clipboard worker) running on the device, which only this computer can start, over a
 * cable or wireless debugging, and which stops when the device restarts.
 */
export function autoClipboard(device: PairedDevice, clipboard: Availability, snapshot: ScreenSnapshot | null, autostart: boolean): AutoClipboard {
  const name = device.name;
  if (clipboard.state === "no_core") return { state: "cannot", text: "Clipboard sync is not available on this computer yet.", action: null };
  if (clipboard.state === "no_peer") {
    return {
      state: "cannot",
      text: clipboard.known
        ? `The AxiHub app on ${name} is an older version without clipboard sync. Update it there first.`
        : `${name} has not said yet what it can do. This shows once it connects.`,
      action: null,
    };
  }
  if (clipboard.state === "off") return { state: "cannot", text: `Clipboard sync with ${name} is switched off.`, action: null };
  if (!snapshot) return { state: "unknown", text: "", action: null };
  if (snapshot.tools.state !== "ready") {
    return {
      state: "cannot",
      text: `Starting it needs the screen tools on this computer. Get them on ${name}’s Screen tab.`,
      action: null,
    };
  }
  const dev = snapshot.devices[device.id];
  const reachable = dev?.readiness.state === "ready";
  const restartNote = autostart ? `It stops when ${name} restarts; AxiHub starts it again when ${name} next connects.` : `It stops when ${name} restarts.`;
  const w: WorkerView | undefined = dev?.worker;
  if (reachable && w) {
    switch (w.state) {
      case "running":
        return { state: "on", text: `On. What you copy on ${name} arrives here by itself. ${restartNote}`, action: "stop" };
      case "not_running":
        return {
          state: "off",
          text: `Off. Copies from ${name} come here only when you share them there. Start it to send them by itself. ${restartNote}`,
          action: "start",
        };
      case "starting":
        return { state: "busy", text: "Starting…", action: null };
      case "stopping":
        return { state: "busy", text: "Stopping…", action: null };
      case "checking":
      case "unknown":
        return { state: "busy", text: "Checking…", action: null };
      case "unavailable":
        return {
          state: "cannot",
          text: w.app_version
            ? `The AxiHub app on ${name} (version ${w.app_version}) cannot do this yet. Update it there.`
            : `${w.message}`,
          action: null,
        };
      case "error":
        return { state: "cannot", text: `Could not ask ${name}: ${w.message}`, action: null };
    }
  }
  const route = dev?.readiness.state === "not_connected" ? dev.readiness.route : null;
  const how =
    route === "cable"
      ? `connect ${name} to this computer with a USB cable`
      : route === "wireless"
        ? `switch on wireless debugging on ${name}`
        : `connect ${name} with a USB cable or wireless debugging`;
  return {
    state: "cannot",
    text: `Not running. It can only be started from this computer while ${name} is connected to it: ${how}. Until then, copies from ${name} come here when you share them there.`,
    action: null,
  };
}

// ---------------------------------------------------------------- keeping wireless debugging on

export function grantText(outcome: GrantOutcome, deviceName: string): { tone: "ok" | "error"; text: string } {
  switch (outcome.outcome) {
    case "granted":
      return { tone: "ok", text: `Done. The AxiHub app on ${deviceName} can now switch wireless debugging back on by itself.` };
    case "needs_developer_option":
      return { tone: "error", text: outcome.message };
    case "permission_not_declared":
      return { tone: "error", text: `The AxiHub app on ${deviceName} is too old for this. Update it there, then try again.` };
    case "app_not_installed":
      return { tone: "error", text: `The AxiHub app is not installed on ${deviceName}.` };
    case "failed":
      return { tone: "error", text: outcome.message };
  }
}

/** Whether the "keep wireless debugging on" place applies to this device now. */
export function wirelessKeepApplies(dev: DeviceScreen | null | undefined): boolean {
  if (!dev || dev.readiness.state !== "ready") return false;
  if (dev.facts?.harmony || dev.wireless?.debugging === "unsupported") return false;
  return dev.connection === "wireless" || !!dev.facts?.wireless_seen || (dev.facts?.api_level ?? 0) >= 30;
}

/** What to show for "Wireless debugging" on a connected device; null when nothing is known (not asked yet, or it could not be read). */
export function wirelessStateText(w: WirelessView | null | undefined): { text: string; detail: string | null } | null {
  switch (w?.debugging) {
    case "enabled":
      return { text: "On", detail: null };
    case "disabled":
      return { text: "Off", detail: null };
    case "unsupported":
      // Not "off": the device cannot have it, so there is nothing to switch on.
      return { text: "Not supported on this device", detail: w.reason };
    default:
      return null;
  }
}

/** A six-digit pairing code, typed with or without spaces. */
export function normalisePairingCode(text: string): string | null {
  const digits = text.replace(/\s+/g, "");
  return /^\d{6}$/.test(digits) ? digits : null;
}

/** host:port as shown on the device. */
export function normaliseAddress(text: string): string | null {
  const t = text.trim();
  const m = /^(\[[0-9a-fA-F:]+\]|[A-Za-z0-9.-]+):(\d{1,5})$/.exec(t);
  if (!m) return null;
  const port = Number(m[2]);
  return port > 0 && port < 65536 ? t : null;
}
