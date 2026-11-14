/**
 * The Screen feature with simulated devices, so every state can be seen and designed without a
 * device. It follows the mock hub's paired list and simulates, for its phone and tablet:
 *
 * - the tools: not downloaded, downloading (with progress), installed, a failed download;
 * - adb: running on the shared port, or another version in the way (a conflict);
 * - the phone over wireless debugging: switched off, connected, its pairing lost (unauthorised),
 *   and the pairing dialog open (discovery then shows it; pairing takes the code 123456);
 * - the tablet over USB (it has no wireless debugging): unplugged, plugged in waiting for "Allow
 *   USB debugging?", connected, and plugged in but not recognised (it then asks which device it is);
 * - mirror sessions: opening, open, switching input mode, reopening for a changed option, the
 *   window closed by the user, the device disconnecting; the tablet's capture warning;
 * - the clipboard worker: not running on the phone (the offer appears when it connects), running
 *   after Start, and unavailable on the tablet (its app is too old);
 * - keeping wireless debugging on: the ColorOS refusal first, granted after "Disable permission
 *   monitoring" is switched on (the Simulate menu does that).
 *
 * Timings are short but real enough to see each step.
 */
import type { DeviceId, HubApi, PairedDevice, Unsubscribe } from "../contract";
import type {
  AdbDevice,
  AdbView,
  Candidate,
  DeviceFacts,
  DeviceScreen,
  EndReason,
  GrantOutcome,
  InputMode,
  Readiness,
  ScreenApi,
  ScreenNotice,
  ScreenSettings,
  ScreenSnapshot,
  SessionView,
  SwitchReport,
  ToolsView,
  WirelessService,
  WirelessView,
  WorkerStart,
  WorkerView,
} from "../screen";
import { HubError } from "../contract";
import { fakeDeviceId } from "./ids";

export type MockPhoneLink = "off" | "connected" | "unauthorized" | "pairing";
export type MockTabletLink = "unplugged" | "prompt" | "connected" | "unknown";
export type MockScreenScenario =
  | "first-use"
  | "fetching"
  | "ready"
  | "session"
  | "phone-off"
  | "phone-pairing"
  | "tablet-prompt"
  | "tablet-unknown"
  | "conflict"
  | "closed"
  | "failed-download";

export const MOCK_SCREEN_TIMING = {
  fetchStepMs: 300,
  fetchSteps: 10,
  openMs: 900,
  switchMs: 900,
  workerMs: 1200,
  pairMs: 1400,
  discoverMs: 500,
} as const;

const PAIRING_CODE = "123456";
const PHONE_SERIAL = "adb-0a1b2c3d-xYz9Ab._adb-tls-connect._tcp";
const TABLET_SERIAL = "TABLET0SERIAL001";
/** The size of the pinned Windows archive, scrcpy-win64-v5.0.1.zip. */
const BUNDLE_BYTES = 11_264_634;

interface DeviceSim {
  id: DeviceId;
  serial: string;
  label: string;
  facts: DeviceFacts;
  prefs: { input_mode: InputMode; audio: boolean; turn_screen_off: boolean };
  session: SessionView | null;
  lastEnd: { reason: EndReason; message: string; at: number } | null;
  worker: WorkerView;
  wireless: WirelessView | null;
  /** The user switched on "Disable permission monitoring" (ColorOS). */
  devOptionOn: boolean;
  manualMatch: boolean;
}

function clone<T>(v: T): T {
  return structuredClone(v);
}

export class MockScreen implements ScreenApi {
  readonly kind = "mock" as const;

  private tools: ToolsView = { state: "missing" };
  private adb: AdbView = { state: "off" };
  private settings: ScreenSettings = { adb_server: "shared", worker_autostart: false };
  private phoneLink: MockPhoneLink = "connected";
  private tabletLink: MockTabletLink = "unplugged";
  private failNextDownload = false;
  private paired: PairedDevice[] = [];
  private readonly sims: Record<"phone" | "tablet", DeviceSim>;
  private readonly changed = new Set<(s: ScreenSnapshot) => void>();
  private readonly notices = new Set<(n: ScreenNotice) => void>();
  private readonly timers = new Set<ReturnType<typeof setTimeout>>();
  private sessionCounter = 0;
  private fetchRun = 0;
  private offered = new Set<string>();

  constructor(hub?: HubApi, scenario: MockScreenScenario = "first-use") {
    const base = (id: DeviceId, serial: string, label: string, facts: DeviceFacts): DeviceSim => ({
      id,
      serial,
      label,
      facts,
      prefs: { input_mode: "touch", audio: true, turn_screen_off: false },
      session: null,
      lastEnd: null,
      worker: { state: "unknown", checked_at: null },
      wireless: null,
      devOptionOn: false,
      manualMatch: false,
    });
    this.sims = {
      phone: base(fakeDeviceId("phone"), PHONE_SERIAL, "OnePlus PJE110", {
        manufacturer: "OnePlus",
        model: "PJE110",
        android_version: "16",
        api_level: 36,
        harmony: false,
        wireless_seen: true,
        usb_seen: false,
      }),
      tablet: base(fakeDeviceId("tablet"), TABLET_SERIAL, "HUAWEI SLG-W09", {
        manufacturer: "HUAWEI",
        model: "SLG-W09",
        android_version: "12",
        api_level: 31,
        harmony: true,
        wireless_seen: false,
        usb_seen: true,
      }),
    };
    this.sims.phone.worker = { state: "not_running", checked_at: Date.now() };
    this.sims.phone.wireless = { debugging: "enabled", reason: null, granted: false, last_grant: null };
    this.sims.tablet.wireless = {
      debugging: "unsupported",
      reason: "HarmonyOS has no Android wireless debugging (the setting reads off and writing it changes nothing).",
      granted: null,
      last_grant: null,
    };
    this.sims.tablet.worker = { state: "unavailable", message: "The installed AxiHub app has no clipboard worker.", app_version: "0.2.0", checked_at: Date.now() };
    this.applyScenario(scenario);
    if (hub) {
      void hub.list_paired().then((p) => {
        this.paired = p;
        this.emit();
      });
      void hub.on("paired_changed", (p) => {
        this.paired = p;
        this.emit();
      });
    }
  }

  private applyScenario(s: MockScreenScenario): void {
    const ready = () => {
      this.tools = { state: "ready", version: "v5.0.1", dir: "C:\\Users\\you\\AppData\\Local\\dev.axihub.desktop\\devicetools\\scrcpy-v5.0.1-win64" };
      this.adb = { state: "running", port: 5037, shared: true, started_by_app: true, build: "37.0.1-15733141" };
    };
    switch (s) {
      case "first-use":
        break;
      case "fetching":
        this.tools = { state: "fetching", stage: "downloading", received: 3_900_000, total: BUNDLE_BYTES };
        break;
      case "failed-download":
        this.tools = { state: "failed", message: "download failed: error sending request for url (https://github.com/Genymobile/scrcpy/releases/download/v5.0.1/scrcpy-win64-v5.0.1.zip)" };
        break;
      case "ready":
        ready();
        break;
      case "session":
        ready();
        this.sims.phone.session = this.newSession(this.sims.phone, true);
        this.sims.phone.worker = { state: "running", checked_at: Date.now() };
        break;
      case "phone-off":
        ready();
        this.phoneLink = "off";
        break;
      case "phone-pairing":
        // Never connected before, with the pairing dialog open on the phone.
        ready();
        this.phoneLink = "pairing";
        this.sims.phone.facts = { ...this.sims.phone.facts, wireless_seen: false };
        break;
      case "tablet-prompt":
        ready();
        this.tabletLink = "prompt";
        break;
      case "tablet-unknown":
        ready();
        this.tabletLink = "unknown";
        break;
      case "conflict":
        ready();
        this.adb = { state: "conflict", port: 5037, running: 40, bundled: 41, message: "an adb server with a different protocol version is already running" };
        break;
      case "closed":
        ready();
        this.sims.phone.lastEnd = { reason: "window_closed", message: "The mirror window was closed.", at: Date.now() - 40_000 };
        break;
    }
  }

  // ---------------------------------------------------------------- snapshot

  private online(key: "phone" | "tablet"): boolean {
    if (this.adb.state !== "running") return false;
    return key === "phone" ? this.phoneLink === "connected" : this.tabletLink === "connected";
  }

  private adbDevices(): AdbDevice[] {
    if (this.adb.state !== "running" || this.tools.state !== "ready") return [];
    const out: AdbDevice[] = [];
    const p = this.sims.phone;
    if (this.phoneLink === "connected" || this.phoneLink === "unauthorized") {
      const auth = this.phoneLink === "connected";
      out.push({
        serial: p.serial,
        label: p.label,
        connection: "wireless",
        state: auth ? "online" : "unauthorized",
        android_version: auth ? "16" : null,
        api_level: auth ? 36 : null,
        matched: p.id,
        match_source: auth ? "file" : "remembered",
        identity: auth ? { status: "found" } : { status: "not_checked" },
        problem: auth
          ? null
          : {
              summary: "The device has not authorised this computer.",
              action: "This computer is not paired with the device (or the pairing expired). Pair again: on the device open Developer options > Wireless debugging > Pair device with pairing code, then pair with the address and code it shows.",
            },
      });
    }
    const t = this.sims.tablet;
    if (this.tabletLink !== "unplugged") {
      const auth = this.tabletLink === "connected" || this.tabletLink === "unknown";
      const known = this.tabletLink !== "unknown" || t.manualMatch;
      out.push({
        serial: t.serial,
        label: t.label,
        connection: "usb",
        state: auth ? "online" : "unauthorized",
        android_version: auth ? "12" : null,
        api_level: auth ? 31 : null,
        matched: known ? t.id : null,
        match_source: known ? (t.manualMatch ? "manual" : "remembered") : null,
        identity: auth ? { status: "file_missing" } : { status: "not_checked" },
        problem: auth
          ? null
          : {
              summary: "The device has not authorised this computer.",
              action: "Unlock the device and tap Allow on the 'Allow USB debugging?' prompt (tick 'Always allow from this computer'). If no prompt appears, unplug and replug the cable, or use Developer options > Revoke USB debugging authorisations and connect again.",
            },
      });
    }
    return out;
  }

  private readiness(key: "phone" | "tablet", unmatched: Candidate[]): Readiness {
    if (this.tools.state === "unsupported") return { state: "unsupported" };
    if (this.tools.state !== "ready") return { state: "no_tools" };
    if (this.adb.state === "conflict" || this.adb.state === "failed") return { state: "adb_problem" };
    if (this.adb.state !== "running") return { state: "starting" };
    const sim = this.sims[key];
    const dev = this.adbDevices().find((d) => d.matched === sim.id);
    if (!dev) return { state: "not_connected", route: key === "phone" ? "wireless" : "cable", candidates: unmatched };
    if (dev.state === "unauthorized") return { state: "unauthorized", connection: dev.connection, action: dev.problem?.action ?? "" };
    return { state: "ready", connection: dev.connection };
  }

  private snapshot(): ScreenSnapshot {
    const all = this.adbDevices();
    const unmatched: Candidate[] = all
      .filter((d) => !d.matched)
      .map((d) => ({ serial: d.serial, label: d.label, connection: d.connection, state: d.state, assignable: d.state === "online", summary: d.problem?.summary ?? null, action: d.problem?.action ?? null }));
    const devices: Record<DeviceId, DeviceScreen> = {};
    for (const key of ["phone", "tablet"] as const) {
      const sim = this.sims[key];
      if (!this.paired.some((d) => d.id === sim.id)) continue;
      const matched = all.find((d) => d.matched === sim.id);
      devices[sim.id] = {
        readiness: this.readiness(key, unmatched),
        serial: matched?.serial ?? null,
        connection: matched?.connection ?? null,
        match_source: matched?.match_source ?? null,
        label: matched?.label ?? null,
        facts: sim.facts,
        prefs: { ...sim.prefs },
        session: sim.session ? { ...sim.session, issues: [...sim.session.issues] } : null,
        last_end: sim.lastEnd,
        worker: this.online(key) ? { ...sim.worker } : { state: "unknown", checked_at: null },
        wireless: this.online(key) ? sim.wireless : null,
      };
    }
    return { tools: clone(this.tools), adb: clone(this.adb), settings: { ...this.settings }, adb_devices: all, devices, test_sessions: {} };
  }

  private emit(): void {
    const s = this.snapshot();
    for (const h of [...this.changed]) h(s);
  }

  private notify(n: ScreenNotice): void {
    for (const h of [...this.notices]) h(n);
  }

  private later(ms: number, fn: () => void): void {
    const t = setTimeout(() => {
      this.timers.delete(t);
      fn();
    }, ms);
    this.timers.add(t);
  }

  dispose(): void {
    for (const t of this.timers) clearTimeout(t);
    this.timers.clear();
  }

  private simOf(deviceId: DeviceId): DeviceSim {
    const sim = Object.values(this.sims).find((s) => s.id === deviceId);
    if (!sim) throw new HubError("That device is not an Android device in this simulation.", "not_found");
    return sim;
  }

  private keyOf(sim: DeviceSim): "phone" | "tablet" {
    return sim === this.sims.phone ? "phone" : "tablet";
  }

  private newSession(sim: DeviceSim, open: boolean): SessionView {
    return {
      id: ++this.sessionCounter,
      phase: open ? "running" : "starting",
      input_mode: sim.prefs.input_mode,
      window_open: open,
      audio: sim.prefs.audio,
      turn_screen_off: sim.prefs.turn_screen_off,
      switching_to: null,
      restarting: false,
      issues:
        sim === this.sims.tablet
          ? [
              {
                severity: "warning",
                message: "The device reported a screen-capture error while starting; scrcpy retries by itself (seen on the HarmonyOS tablet).",
                hint: null,
                raw: "[server] ERROR: Capture/encoding error: java.lang.IllegalArgumentException",
              },
            ]
          : [],
      started_at: Date.now(),
    };
  }

  /** A device became reachable: check its worker and offer it. */
  private becameReachable(key: "phone" | "tablet"): void {
    const sim = this.sims[key];
    if (key !== "phone" || sim.worker.state !== "not_running" || this.offered.has(sim.id)) return;
    this.offered.add(sim.id);
    if (this.settings.worker_autostart) {
      void this.workerStart(sim.id).then(() => this.notify({ kind: "worker_started", device_id: sim.id, message: "Automatic clipboard started." }));
    } else {
      this.later(400, () => this.notify({ kind: "worker_offer", device_id: sim.id, message: "Its clipboard worker is not running." }));
    }
  }

  private endSession(sim: DeviceSim, reason: EndReason, message: string): void {
    if (!sim.session) return;
    sim.session = null;
    sim.lastEnd = reason === "stopped_by_caller" ? null : { reason, message, at: Date.now() };
    this.emit();
    if (reason !== "stopped_by_caller" && reason !== "window_closed") this.notify({ kind: "session_ended", device_id: sim.id, message });
  }

  // ---------------------------------------------------------------- simulation controls (the Simulate menu)

  getPhoneLink(): MockPhoneLink {
    return this.phoneLink;
  }
  getTabletLink(): MockTabletLink {
    return this.tabletLink;
  }
  toolsInstalled(): boolean {
    return this.tools.state === "ready";
  }
  hasConflict(): boolean {
    return this.adb.state === "conflict";
  }

  setPhoneLink(link: MockPhoneLink): void {
    const was = this.online("phone");
    this.phoneLink = link;
    if (!this.online("phone")) {
      this.offered.delete(this.sims.phone.id);
      if (this.sims.phone.session) this.endSession(this.sims.phone, "device_disconnected", "The device was disconnected (cable unplugged, wireless debugging switched off, or Wi-Fi dropped).");
      this.sims.phone.worker = { state: "not_running", checked_at: Date.now() };
    }
    this.emit();
    if (!was && this.online("phone")) this.becameReachable("phone");
  }

  setTabletLink(link: MockTabletLink): void {
    this.tabletLink = link;
    if (!this.online("tablet") && this.sims.tablet.session) {
      this.endSession(this.sims.tablet, "device_disconnected", "The device was disconnected (cable unplugged, wireless debugging switched off, or Wi-Fi dropped).");
    }
    if (link !== "unknown") this.sims.tablet.manualMatch = link === "connected" && this.sims.tablet.manualMatch;
    this.emit();
  }

  setToolsInstalled(on: boolean): void {
    if (on) {
      this.applyScenario("ready");
    } else {
      for (const sim of Object.values(this.sims)) sim.session = null;
      this.tools = { state: "missing" };
      this.adb = { state: "off" };
    }
    this.emit();
  }

  setConflict(on: boolean): void {
    if (this.tools.state !== "ready") this.applyScenario("ready");
    if (on) {
      for (const sim of Object.values(this.sims)) if (sim.session) this.endSession(sim, "killed", "scrcpy was terminated from outside.");
      this.adb = { state: "conflict", port: 5037, running: 40, bundled: 41, message: "an adb server with a different protocol version is already running" };
    } else {
      this.adb = { state: "running", port: this.settings.adb_server === "own" ? 5038 : 5037, shared: this.settings.adb_server === "shared", started_by_app: true, build: "37.0.1-15733141" };
    }
    this.emit();
  }

  setFailNextDownload(on: boolean): void {
    this.failNextDownload = on;
  }

  /** The user closed the mirror window. */
  simulateWindowClosed(deviceId: DeviceId): void {
    const sim = this.simOf(deviceId);
    this.endSession(sim, "window_closed", "The mirror window was closed.");
  }

  /** The device restarted: the worker is gone, and so is wireless debugging. */
  simulateRestart(deviceId: DeviceId): void {
    const sim = this.simOf(deviceId);
    if (sim === this.sims.phone) this.setPhoneLink("off");
    else this.setTabletLink("unplugged");
    sim.worker = sim === this.sims.phone ? { state: "not_running", checked_at: Date.now() } : sim.worker;
    this.emit();
  }

  /** ColorOS: the user switched on "Disable permission monitoring". */
  simulateDeveloperOption(): void {
    this.sims.phone.devOptionOn = true;
  }

  // ---------------------------------------------------------------- ScreenApi

  async state(): Promise<ScreenSnapshot> {
    return this.snapshot();
  }

  async fetchTools(): Promise<void> {
    if (this.tools.state === "ready" || this.tools.state === "fetching") return;
    this.tools = { state: "fetching", stage: "downloading", received: 0, total: BUNDLE_BYTES };
    this.emit();
    const run = ++this.fetchRun;
    const step = (ms: number, fn: () => void) => this.later(ms, () => run === this.fetchRun && fn());
    const { fetchStepMs, fetchSteps } = MOCK_SCREEN_TIMING;
    for (let i = 1; i <= fetchSteps; i++) {
      step(i * fetchStepMs, () => {
        if (this.failNextDownload && i === Math.ceil(fetchSteps / 2)) {
          this.failNextDownload = false;
          this.fetchRun++;
          this.tools = { state: "failed", message: "download failed: the connection was reset" };
          this.emit();
          return;
        }
        this.tools = { state: "fetching", stage: "downloading", received: Math.round((BUNDLE_BYTES * i) / fetchSteps), total: BUNDLE_BYTES };
        this.emit();
      });
    }
    step((fetchSteps + 1) * fetchStepMs, () => {
      this.tools = { state: "fetching", stage: "verifying", received: 0, total: null };
      this.emit();
    });
    step((fetchSteps + 2) * fetchStepMs, () => {
      this.tools = { state: "fetching", stage: "extracting", received: 18, total: 27 };
      this.emit();
    });
    step((fetchSteps + 3) * fetchStepMs, () => {
      this.applyScenario("ready");
      this.adb = { state: "starting", port: 5037 };
      this.emit();
      this.later(600, () => {
        this.adb = { state: "running", port: this.settings.adb_server === "own" ? 5038 : 5037, shared: this.settings.adb_server === "shared", started_by_app: true, build: "37.0.1-15733141" };
        this.emit();
        if (this.online("phone")) this.becameReachable("phone");
      });
    });
  }

  async updateSettings(patch: Partial<ScreenSettings>): Promise<ScreenSnapshot> {
    this.settings = { ...this.settings, ...patch };
    if (patch.adb_server && this.adb.state !== "off") {
      for (const sim of Object.values(this.sims)) if (sim.session) this.endSession(sim, "stopped_by_caller", "");
      const own = patch.adb_server === "own";
      this.adb = { state: "running", port: own ? 5038 : 5037, shared: !own, started_by_app: true, build: "37.0.1-15733141" };
    }
    if (patch.worker_autostart && this.online("phone") && this.sims.phone.worker.state === "not_running") void this.workerStart(this.sims.phone.id);
    this.emit();
    return this.snapshot();
  }

  async replaceAdbServer(): Promise<void> {
    await new Promise((r) => setTimeout(r, 500));
    this.adb = { state: "running", port: 5037, shared: true, started_by_app: true, build: "37.0.1-15733141" };
    this.emit();
  }

  async discover(): Promise<WirelessService[]> {
    await new Promise((r) => setTimeout(r, MOCK_SCREEN_TIMING.discoverMs));
    const out: WirelessService[] = [];
    if (this.phoneLink === "pairing") out.push({ name: "adb-0a1b2c3d-xYz9Ab", kind: "pairing", address: "10.0.0.27:40111", host: "10.0.0.27", port: 40111 });
    if (this.phoneLink !== "off") out.push({ name: "adb-0a1b2c3d-xYz9Ab", kind: "connect", address: "10.0.0.27:37013", host: "10.0.0.27", port: 37013 });
    return out;
  }

  async pair(address: string, code: string): Promise<{ message: string; connected: string | null }> {
    await new Promise((r) => setTimeout(r, MOCK_SCREEN_TIMING.pairMs));
    if (code.replace(/\s+/g, "") !== PAIRING_CODE || this.phoneLink !== "pairing" || !address.startsWith("10.0.0.27:")) {
      throw new HubError(
        "Pairing failed: wrong code or the dialog was closed. Check that the pairing dialog is still open on the device (Developer options > Wireless debugging > Pair device with pairing code), that the address and port are the ones in that dialog (not the port on the main Wireless debugging screen), and that the code is the current one.",
        "failed",
      );
    }
    this.setPhoneLink("connected");
    return { message: "Successfully paired to 10.0.0.27:40111", connected: "10.0.0.27:37013" };
  }

  async connect(address: string): Promise<{ address: string; already_connected: boolean }> {
    await new Promise((r) => setTimeout(r, 700));
    if (this.phoneLink === "connected") return { address, already_connected: true };
    if (this.phoneLink === "off" || !address.startsWith("10.0.0.27:")) {
      throw new HubError(`Could not connect to ${address}: no answer within 12 s. The address is unreachable or the port is stale: wireless debugging picks a new port after every restart or toggle, so read the current one on the device or from discovery.`, "failed");
    }
    this.setPhoneLink("connected");
    return { address, already_connected: false };
  }

  async assign(deviceId: DeviceId, serial: string): Promise<void> {
    const sim = this.simOf(deviceId);
    if (serial !== sim.serial) throw new HubError("In this simulation only the tablet can be chosen.", "invalid_argument");
    sim.manualMatch = true;
    this.tabletLink = "connected";
    this.emit();
  }

  async forget(deviceId: DeviceId): Promise<void> {
    const sim = this.simOf(deviceId);
    sim.manualMatch = false;
    if (sim === this.sims.tablet && this.tabletLink === "connected") this.tabletLink = "unknown";
    this.emit();
  }

  async start(deviceId: DeviceId): Promise<void> {
    const sim = this.simOf(deviceId);
    if (!this.online(this.keyOf(sim))) throw new HubError("The device is not connected to this computer over a cable or wireless debugging.", "failed");
    if (sim.session) return;
    sim.lastEnd = null;
    sim.session = this.newSession(sim, false);
    this.emit();
    const id = sim.session.id;
    this.later(MOCK_SCREEN_TIMING.openMs, () => {
      if (sim.session?.id !== id) return;
      sim.session = { ...sim.session, phase: "running", window_open: true };
      this.emit();
    });
  }

  async stop(deviceId: DeviceId): Promise<void> {
    const sim = this.simOf(deviceId);
    if (!sim.session) return;
    sim.session = { ...sim.session, phase: "stopping" };
    this.emit();
    await new Promise((r) => setTimeout(r, 250));
    this.endSession(sim, "stopped_by_caller", "The session was stopped.");
  }

  async setInputMode(deviceId: DeviceId, mode: InputMode): Promise<SwitchReport | null> {
    const sim = this.simOf(deviceId);
    const from = sim.prefs.input_mode;
    sim.prefs.input_mode = mode;
    if (!sim.session || sim.session.input_mode === mode) {
      this.emit();
      return null;
    }
    sim.session = { ...sim.session, phase: "switching", switching_to: mode };
    this.emit();
    await new Promise((r) => setTimeout(r, MOCK_SCREEN_TIMING.switchMs));
    if (!sim.session) throw new HubError("The session ended during the switch.", "failed");
    sim.session = { ...sim.session, phase: "running", switching_to: null, input_mode: mode };
    this.emit();
    return { from, to: mode, window_ready_ms: 654, old_closed_ms: 934, total_ms: 934 };
  }

  async setOptions(deviceId: DeviceId, options: { audio?: boolean; turn_screen_off?: boolean }): Promise<void> {
    const sim = this.simOf(deviceId);
    sim.prefs = { ...sim.prefs, ...(options.audio !== undefined ? { audio: options.audio } : {}), ...(options.turn_screen_off !== undefined ? { turn_screen_off: options.turn_screen_off } : {}) };
    if (!sim.session) {
      this.emit();
      return;
    }
    sim.session = { ...sim.session, restarting: true };
    this.emit();
    await new Promise((r) => setTimeout(r, MOCK_SCREEN_TIMING.openMs + 400));
    if (!sim.session) return;
    sim.session = { ...this.newSession(sim, true), input_mode: sim.session.input_mode };
    this.emit();
  }

  async showWindow(deviceId: DeviceId): Promise<void> {
    const sim = this.simOf(deviceId);
    if (!sim.session) throw new HubError("The screen is not open.", "not_found");
  }

  async workerStart(deviceId: DeviceId): Promise<WorkerStart> {
    const sim = this.simOf(deviceId);
    if (sim === this.sims.tablet) {
      return { outcome: "did_not_start", message: "The installed AxiHub app (version 0.2.0) has no clipboard worker yet.", app_version: "0.2.0" };
    }
    if (sim.worker.state === "running") return { outcome: "already_running", pids: [21877] };
    sim.worker = { state: "starting", checked_at: sim.worker.checked_at };
    this.emit();
    await new Promise((r) => setTimeout(r, MOCK_SCREEN_TIMING.workerMs));
    sim.worker = { state: "running", checked_at: Date.now() };
    this.emit();
    return { outcome: "started", pids: [21877] };
  }

  async workerStop(deviceId: DeviceId): Promise<void> {
    const sim = this.simOf(deviceId);
    sim.worker = { state: "stopping", checked_at: sim.worker.checked_at };
    this.emit();
    await new Promise((r) => setTimeout(r, 500));
    sim.worker = { state: "not_running", checked_at: Date.now() };
    this.emit();
  }

  async workerCheck(deviceId: DeviceId): Promise<boolean | null> {
    const sim = this.simOf(deviceId);
    this.emit();
    return this.online(this.keyOf(sim)) ? sim.worker.state === "running" : null;
  }

  async wirelessCheck(deviceId: DeviceId): Promise<WirelessView> {
    const sim = this.simOf(deviceId);
    return sim.wireless ?? { debugging: "unknown", reason: null, granted: null, last_grant: null };
  }

  async wirelessGrant(deviceId: DeviceId): Promise<GrantOutcome> {
    const sim = this.simOf(deviceId);
    await new Promise((r) => setTimeout(r, 600));
    const outcome: GrantOutcome = sim.devOptionOn
      ? { outcome: "granted" }
      : {
          outcome: "needs_developer_option",
          message:
            "This device refused to let the computer grant the permission (the error mentions GRANT_RUNTIME_PERMISSIONS). On ColorOS / OnePlus (and some other manufacturers' Android) this needs a Developer option: open Settings > Developer options and turn on 'Disable permission monitoring' (newer versions may call it 'Disable system optimization'; on Xiaomi it is 'USB debugging (Security settings)'). Restart the device if it asks, reconnect it, and try again.",
        };
    sim.wireless = { debugging: sim.wireless?.debugging ?? "enabled", reason: sim.wireless?.reason ?? null, granted: outcome.outcome === "granted", last_grant: outcome };
    this.emit();
    return outcome;
  }

  async onChanged(handler: (s: ScreenSnapshot) => void): Promise<Unsubscribe> {
    this.changed.add(handler);
    return () => this.changed.delete(handler);
  }

  async onNotice(handler: (n: ScreenNotice) => void): Promise<Unsubscribe> {
    this.notices.add(handler);
    return () => this.notices.delete(handler);
  }
}

export function isMockScreen(api: ScreenApi): api is MockScreen {
  return api instanceof MockScreen;
}
