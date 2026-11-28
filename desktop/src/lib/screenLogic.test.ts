import { describe, expect, it } from "vitest";
import type { Capability, PairedDevice, SelfInfo } from "../api/contract";
import type { DeviceScreen, ScreenSnapshot, SessionView } from "../api/screen";
import { deviceFeatures, deviceTabs } from "./features";
import {
  adbProblem,
  autoClipboard,
  candidateLine,
  developerOptionsHint,
  endNote,
  grantText,
  isAndroidDevice,
  normaliseAddress,
  normalisePairingCode,
  screenPanel,
  sessionLine,
  toolsProgress,
  wirelessKeepApplies,
  wirelessStateText,
} from "./screen";

const BOTH: ("source" | "sink")[] = ["source", "sink"];
const cap = (id: string): Capability => ({ id, roles: BOTH, version: 1 });
const ALL = [cap("status"), cap("clipboard"), cap("notifications"), cap("files"), cap("link"), cap("ring")];

function self(): SelfInfo {
  return { id: "me", name: "PC", device_type: "desktop", platform: "windows", app_version: "0.1.0", status: null, capabilities: [cap("status"), cap("clipboard"), { id: "notifications", roles: ["sink"], version: 1 }, cap("files"), cap("link"), cap("ring")], model: null };
}

function device(over: Partial<PairedDevice> = {}): PairedDevice {
  return {
    id: "phone",
    name: "Pixel phone",
    device_type: "phone",
    platform: "android",
    paired_at: 1,
    state: "online",
    path: "direct",
    rtt_ms: 10,
    last_seen: 1,
    status: null,
    capabilities: ALL,
    disabled_capabilities: [],
    addresses: [],
    model: null,
    ...over,
  };
}

function dev(over: Partial<DeviceScreen> = {}): DeviceScreen {
  return {
    readiness: { state: "ready", connection: "wireless" },
    serial: "adb-0a1b2c3d-xYz9Ab._adb-tls-connect._tcp",
    connection: "wireless",
    match_source: "file",
    label: "OnePlus PJE110",
    facts: { manufacturer: "OnePlus", model: "PJE110", android_version: "16", api_level: 36, harmony: false, wireless_seen: true, usb_seen: false },
    prefs: { input_mode: "touch", audio: true, turn_screen_off: false },
    session: null,
    last_end: null,
    worker: { state: "not_running", checked_at: 1 },
    wireless: null,
    ...over,
  };
}

function snap(over: Partial<ScreenSnapshot> = {}, devices: Record<string, DeviceScreen> = { phone: dev() }): ScreenSnapshot {
  return {
    tools: { state: "ready", version: "v5.0.1", dir: "x" },
    adb: { state: "running", port: 5037, shared: true, started_by_app: false, build: "37.0.1" },
    settings: { adb_server: "shared", worker_autostart: false },
    adb_devices: [],
    devices,
    test_sessions: {},
    ...over,
  };
}

function session(over: Partial<SessionView> = {}): SessionView {
  return { id: 1, phase: "running", input_mode: "touch", window_open: true, audio: true, turn_screen_off: false, switching_to: null, restarting: false, issues: [], started_at: 1, ...over };
}

describe("which devices have a Screen view", () => {
  it("is every Android device, and a phone or tablet whose platform is not known yet", () => {
    expect(isAndroidDevice(device())).toBe(true);
    expect(isAndroidDevice(device({ platform: null, device_type: "tablet" }))).toBe(true);
    expect(isAndroidDevice(device({ platform: "windows", device_type: "laptop" }))).toBe(false);
    expect(isAndroidDevice(device({ platform: null, device_type: "desktop" }))).toBe(false);
  });

  it("puts Screen second among the views, whatever the capabilities", () => {
    const phase1 = device({ capabilities: [cap("status")] });
    expect(deviceTabs(deviceFeatures(self(), phase1), { android: true })).toEqual(["overview", "screen", "details"]);
    expect(deviceTabs(deviceFeatures(self(), device()), { android: true })).toEqual(["overview", "screen", "notifications", "files", "details"]);
    expect(deviceTabs(deviceFeatures(self(), device({ platform: "linux", device_type: "laptop" })))).not.toContain("screen");
  });
});

describe("the Screen view's state", () => {
  it("waits for the first snapshot", () => {
    expect(screenPanel(null, "phone").kind).toBe("loading");
  });

  it("asks for the tools first, and shows their download", () => {
    expect(screenPanel(snap({ tools: { state: "missing" } }), "phone")).toEqual({ kind: "tools", tools: { state: "missing" } });
    const fetching = screenPanel(snap({ tools: { state: "fetching", stage: "downloading", received: 1, total: 2 } }), "phone");
    expect(fetching.kind).toBe("tools");
    expect(screenPanel(snap({ tools: { state: "unsupported", message: "no" } }), "phone")).toEqual({ kind: "unsupported", message: "no" });
  });

  it("explains an adb server in the way before anything about the device", () => {
    const adb = { state: "conflict" as const, port: 5037, running: 40, bundled: 41, message: "m" };
    expect(screenPanel(snap({ adb }), "phone")).toEqual({ kind: "adb_problem", adb });
    expect(adbProblem(adb).title).toMatch(/in the way/);
    expect(adbProblem({ state: "failed", port: 5037, message: "No answer." }).text).toMatch(/No answer\. AxiHub tries again/);
  });

  it("shows how to connect, for the device's route", () => {
    const candidates = [{ serial: "X", label: "HUAWEI SLG-W09", connection: "usb" as const, state: "unauthorized" as const, assignable: false, summary: null, action: "Tap Allow" }];
    const p = screenPanel(snap({}, { phone: dev({ readiness: { state: "not_connected", route: "cable", candidates } }) }), "phone");
    expect(p).toMatchObject({ kind: "connect", route: "cable", candidates });
    expect(candidateLine(candidates[0]!)).toBe("HUAWEI SLG-W09, connected by USB cable, waiting for you to allow this computer on it.");
  });

  it("separates not allowed, not answering and ready", () => {
    expect(screenPanel(snap({}, { phone: dev({ readiness: { state: "unauthorized", connection: "usb", action: "a" } }) }), "phone").kind).toBe("unauthorized");
    expect(screenPanel(snap({}, { phone: dev({ readiness: { state: "problem", connection: "wireless", summary: "s", action: "a" } }) }), "phone").kind).toBe("problem");
    const end = { reason: "window_closed" as const, message: "closed", at: 1 };
    expect(screenPanel(snap({}, { phone: dev({ last_end: end }) }), "phone")).toEqual({ kind: "ready", connection: "wireless", lastEnd: end });
  });

  it("keeps an open session's controls whatever else happens", () => {
    const s = session();
    const p = screenPanel(snap({ adb: { state: "failed", port: 5037, message: "x" } }, { phone: dev({ session: s }) }), "phone");
    expect(p).toEqual({ kind: "session", connection: "wireless", session: s });
    expect(screenPanel(snap({}, { phone: dev({ session: session({ phase: "ended" }) }) }), "phone").kind).toBe("ready");
  });

  it("says how a session ended, except when it was stopped here", () => {
    expect(endNote(null, "Pixel phone")).toBeNull();
    expect(endNote({ reason: "stopped_by_caller", message: "", at: 1 }, "Pixel phone")).toBeNull();
    expect(endNote({ reason: "window_closed", message: "", at: 1 }, "Pixel phone")).toMatchObject({ tone: "info" });
    expect(endNote({ reason: "device_disconnected", message: "", at: 1 }, "Pixel phone")).toMatchObject({ title: "Pixel phone disconnected.", tone: "error" });
    expect(endNote({ reason: "start_failed", message: "No device.", at: 1 }, "Pixel phone")?.text).toBe("No device.");
  });

  it("describes an open session in one line", () => {
    expect(sessionLine(session({ window_open: false, phase: "starting" }))).toBe("Opening the window…");
    expect(sessionLine(session())).toBe("In its own window, in touch mode.");
    expect(sessionLine(session({ switching_to: "mouse", phase: "switching" }))).toMatch(/^Switching to mouse mode/);
    expect(sessionLine(session({ restarting: true }))).toMatch(/Reopening/);
  });

  it("shows download progress", () => {
    expect(toolsProgress({ state: "fetching", stage: "downloading", received: 4_718_592, total: 9_437_184 })).toEqual({ text: "Downloading… 4.5 MB of 9.0 MB", fraction: 0.5 });
    expect(toolsProgress({ state: "fetching", stage: "downloading", received: 0, total: null }).fraction).toBeNull();
    expect(toolsProgress({ state: "fetching", stage: "verifying", received: 0, total: null }).text).toBe("Checking the download…");
    expect(toolsProgress({ state: "missing" }).text).toBe("");
  });

  it("gives HarmonyOS its own way to Developer options", () => {
    expect(developerOptionsHint("tablet", { ...dev().facts!, harmony: true })).toMatch(/System & updates.*About tablet/);
    expect(developerOptionsHint("phone", null)).toMatch(/About phone/);
  });
});

describe("automatic clipboard from an Android device", () => {
  const ready = deviceFeatures(self(), device()).clipboard;

  it("can be started while the device is connected and the worker is not running", () => {
    const v = autoClipboard(device(), ready, snap(), false);
    expect(v).toMatchObject({ state: "off", action: "start" });
    expect(v.text).toMatch(/stops when Pixel phone restarts\.$/);
  });

  it("is on, with Stop, while the worker runs; mentions restarting it by itself when that is set", () => {
    const v = autoClipboard(device(), ready, snap({}, { phone: dev({ worker: { state: "running", checked_at: 1 } }) }), true);
    expect(v).toMatchObject({ state: "on", action: "stop" });
    expect(v.text).toMatch(/starts it again when Pixel phone next connects/);
  });

  it("explains why not, plainly", () => {
    const off = autoClipboard(device(), ready, snap({}, { phone: dev({ readiness: { state: "not_connected", route: "wireless", candidates: [] } }) }), false);
    expect(off).toMatchObject({ state: "cannot", action: null });
    expect(off.text).toMatch(/switch on wireless debugging on Pixel phone/);
    const cable = autoClipboard(device(), ready, snap({}, { phone: dev({ readiness: { state: "not_connected", route: "cable", candidates: [] } }) }), false);
    expect(cable.text).toMatch(/USB cable/);
    expect(autoClipboard(device(), ready, snap({ tools: { state: "missing" } }), false).text).toMatch(/screen tools/);
    const old = autoClipboard(device(), ready, snap({}, { phone: dev({ worker: { state: "unavailable", message: "m", app_version: "0.2.0", checked_at: 1 } }) }), false);
    expect(old.text).toMatch(/version 0\.2\.0\) cannot do this yet/);
    const phase1 = device({ capabilities: [cap("status")] });
    expect(autoClipboard(phase1, deviceFeatures(self(), phase1).clipboard, snap(), false).text).toMatch(/older version without clipboard sync/);
    const switchedOff = device({ disabled_capabilities: ["clipboard"] });
    expect(autoClipboard(switchedOff, deviceFeatures(self(), switchedOff).clipboard, snap(), false).state).toBe("cannot");
  });

  it("shows work in progress as busy", () => {
    expect(autoClipboard(device(), ready, snap({}, { phone: dev({ worker: { state: "starting", checked_at: 1 } }) }), false).state).toBe("busy");
    expect(autoClipboard(device(), ready, null, false).state).toBe("unknown");
  });
});

describe("keeping wireless debugging on", () => {
  it("applies to a connected device that has wireless debugging, not to HarmonyOS", () => {
    expect(wirelessKeepApplies(dev())).toBe(true);
    expect(wirelessKeepApplies(dev({ readiness: { state: "not_connected", route: "wireless", candidates: [] } }))).toBe(false);
    expect(wirelessKeepApplies(dev({ connection: "usb", facts: { ...dev().facts!, harmony: true, wireless_seen: false } }))).toBe(false);
    expect(wirelessKeepApplies(null)).toBe(false);
  });

  it("does not apply to a device the library says has no wireless debugging", () => {
    const unsupported = { debugging: "unsupported" as const, reason: "HarmonyOS has no wireless debugging.", granted: null, last_grant: null };
    expect(wirelessKeepApplies(dev({ wireless: unsupported }))).toBe(false);
  });

  it("says 'not supported', never 'off', for a device without it", () => {
    const base = { reason: null, granted: null, last_grant: null };
    expect(wirelessStateText({ ...base, debugging: "enabled" })).toEqual({ text: "On", detail: null });
    expect(wirelessStateText({ ...base, debugging: "disabled" })).toEqual({ text: "Off", detail: null });
    expect(wirelessStateText({ ...base, debugging: "unsupported", reason: "Android before 11." })).toEqual({ text: "Not supported on this device", detail: "Android before 11." });
    expect(wirelessStateText({ ...base, debugging: "unknown" })).toBeNull();
    expect(wirelessStateText(null)).toBeNull();
  });

  it("passes on the ColorOS instruction", () => {
    const r = grantText({ outcome: "needs_developer_option", message: "Turn on 'Disable permission monitoring'." }, "Pixel phone");
    expect(r).toEqual({ tone: "error", text: "Turn on 'Disable permission monitoring'." });
    expect(grantText({ outcome: "granted" }, "Pixel phone").tone).toBe("ok");
    expect(grantText({ outcome: "permission_not_declared", message: "x" }, "Pixel phone").text).toMatch(/too old/);
  });
});

describe("typed input", () => {
  it("takes a pairing code with or without a space", () => {
    expect(normalisePairingCode("123 456")).toBe("123456");
    expect(normalisePairingCode("12345")).toBeNull();
    expect(normalisePairingCode("12345a")).toBeNull();
  });

  it("takes host:port addresses", () => {
    expect(normaliseAddress(" 10.0.0.27:37013 ")).toBe("10.0.0.27:37013");
    expect(normaliseAddress("[fe80::1]:5555")).toBe("[fe80::1]:5555");
    expect(normaliseAddress("10.0.0.27")).toBeNull();
    expect(normaliseAddress("10.0.0.27:70000")).toBeNull();
  });
});
