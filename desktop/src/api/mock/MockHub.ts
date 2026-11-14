/**
 * MOCK BACKEND. An in-memory simulation of the core, for developing and reviewing
 * the UI before the core is wired in. Nothing here touches the network or the
 * operating system. The UI marks every screen as mock data while this is active.
 *
 * It follows the contract's behaviour where the contract states it (pairing only
 * while open, 90-second session expiry with `expires_at`, two-minute offers, a token
 * offer's session that must be confirmed without a code, cancel, full-value events)
 * and makes plausible choices where it is silent; those are listed in README.md.
 */
import {
  HubError,
  PAIRING_OFFER_TTL_MS,
  PAIRING_SESSION_TIMEOUT_MS,
  isTerminalStage,
  type Capability,
  type ClipboardContent,
  type ClipboardSettings,
  type DeviceId,
  type FileSettings,
  type HistoryApp,
  type HubApi,
  type HubEventName,
  type HubEvents,
  type LogEntry,
  type LogLevel,
  type NearbyDevice,
  type NotificationItem,
  type NotificationListState,
  type NotificationSettings,
  type PairedDevice,
  type PairingOffer,
  type PairingPeer,
  type PairingSession,
  type PairingStage,
  type PingResult,
  type Platform,
  type SelfInfo,
  type Settings,
  type Transfer,
  type Unsubscribe,
} from "../contract";
import { fakeDeviceId, randomBase32, randomCode } from "./ids";
import { MockPhase2 } from "./phase2";

/** How the simulated other side answers a pairing request. */
export type PeerOutcome = "accept" | "decline" | "no_answer" | "unreachable";

/** Simulation timings, exported so tests can step through them. */
export const MOCK_TIMING = {
  /** Outgoing session: "connecting" to the next stage. */
  connectMs: 1200,
  /** After I accept: until the peer answers. */
  peerAnswerMs: 2200,
  /** A new paired device: "connecting" until "online". */
  firstConnectMs: 1500,
  /** Nearby discovery: when the unpaired devices show up after start. */
  discoveryMs: [1800, 5200] as const,
  /** Background simulation tick. */
  tickMs: 4000,
  /** The Linux laptop: connecting at start, then relayed, then direct. */
  laptopRelayAtMs: 5000,
  laptopDirectAtMs: 22000,
} as const;

/** The token format the mock issues and accepts: the real shape, "axihub0:<id hex>:<secret>:<expiry>:<name>". */
export const MOCK_TOKEN_PATTERN = /^axihub0:[0-9a-f]{64}:[a-z2-7]{16,}:\d{6,}:.+$/;

/** The log buffer the core keeps (contract: up to 5000 entries). */
const LOG_BUFFER = 5000;

interface NearbyFixture extends Omit<NearbyDevice, "platform"> {
  /** The device's real platform. `list_nearby` shows it only once the device is paired, as the core does. */
  realPlatform: Platform;
  outcome: PeerOutcome;
  /** When it appears on the network, ms after start. 0 = present from the start. */
  appearsAtMs: number;
}

interface SessionRecord {
  session: PairingSession;
  outcome: PeerOutcome;
  platform: Platform | null;
  timers: ReturnType<typeof setTimeout>[];
}

export interface MockHubOptions {
  /** Random source; tests pass a deterministic one. */
  random?: () => number;
  /** Run the background simulation (battery drift, latency jitter, connection changes). */
  simulate?: boolean;
  /** This device's platform. Defaults to a guess from the browser. */
  platform?: Platform;
  /** "empty": no paired devices and nothing nearby, for the first-run screens. */
  scenario?: "default" | "empty";
  /** Delay before get_self answers, to see the start-up screen. */
  startDelayMs?: number;
  /** Make get_self fail, to see the start-up error screen. */
  failStart?: boolean;
  /**
   * Whether this simulated hub implements phase 2 (default true). False gives the same picture as
   * a core without phase 2: this device offers only "status", and the phase 2 commands fail.
   */
  phase2?: boolean;
}

type Role = "source" | "sink";
const BOTH: Role[] = ["source", "sink"];

/** What a simulated Android device offers. */
function androidCapabilities(phase2: boolean): Capability[] {
  const caps: Capability[] = [{ id: "status", roles: [...BOTH], version: 1 }];
  if (!phase2) return caps;
  return [
    ...caps,
    { id: "clipboard", roles: [...BOTH], version: 1 },
    { id: "notifications", roles: [...BOTH], version: 1 },
    { id: "files", roles: [...BOTH], version: 1 },
    { id: "link", roles: [...BOTH], version: 1 },
    { id: "ring", roles: [...BOTH], version: 1 },
  ];
}

/** What a simulated computer offers: notifications as a sink only (a computer as a source is deferred). */
function computerCapabilities(phase2: boolean): Capability[] {
  const caps: Capability[] = [{ id: "status", roles: [...BOTH], version: 1 }];
  if (!phase2) return caps;
  return [
    ...caps,
    { id: "clipboard", roles: [...BOTH], version: 1 },
    { id: "notifications", roles: ["sink"], version: 1 },
    { id: "files", roles: [...BOTH], version: 1 },
    { id: "link", roles: [...BOTH], version: 1 },
    { id: "ring", roles: [...BOTH], version: 1 },
  ];
}

type Handler<E extends HubEventName> = (payload: HubEvents[E]) => void;

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

function guessPlatform(): Platform {
  if (typeof navigator !== "undefined" && /linux/i.test(navigator.userAgent) && !/android/i.test(navigator.userAgent)) {
    return "linux";
  }
  return "windows";
}

function clone<T>(value: T): T {
  return structuredClone(value);
}

export class MockHub implements HubApi {
  readonly kind = "mock" as const;

  private readonly random: () => number;
  private readonly startedAt = Date.now();
  private readonly listeners = new Map<HubEventName, Set<Handler<HubEventName>>>();
  private readonly timers = new Set<ReturnType<typeof setTimeout>>();
  private tickTimer: ReturnType<typeof setInterval> | null = null;

  private self: SelfInfo;
  private settings: Settings;
  private paired: PairedDevice[];
  private nearbyFixtures: NearbyFixture[];
  private nearbyHidden = false;
  private logBuffer: LogEntry[] = [];
  private pairingOpen = false;
  private offer: PairingOffer | null = null;
  private sessions = new Map<string, SessionRecord>();
  private sessionCounter = 0;
  private nextOutcome: PeerOutcome | null = null;
  private tickCount = 0;
  private readonly startDelayMs: number;
  private readonly failStart: boolean;
  private readonly hasPhase2: boolean;
  /** The phase 2 simulation; null when this hub is set up without phase 2. */
  readonly phase2: MockPhase2 | null;

  constructor(options: MockHubOptions = {}) {
    this.random = options.random ?? Math.random;
    this.startDelayMs = options.startDelayMs ?? 0;
    this.failStart = options.failStart ?? false;
    this.hasPhase2 = options.phase2 ?? true;
    const platform = options.platform ?? guessPlatform();
    const now = this.startedAt;

    this.settings = {
      device_name: platform === "linux" ? "Plasma desktop" : "Study PC",
      start_at_login: false,
      local_network_only: false,
    };
    this.self = {
      id: fakeDeviceId("self"),
      name: this.settings.device_name,
      device_type: "desktop",
      platform,
      app_version: "0.1.0",
      status: { battery_percent: null, charging: null, network: "ethernet", updated_at: now },
      capabilities: computerCapabilities(this.hasPhase2),
    };

    const android = androidCapabilities(this.hasPhase2);
    const computer = computerCapabilities(this.hasPhase2);

    this.paired = [
      {
        id: fakeDeviceId("phone"),
        name: "OnePlus Ace 3",
        device_type: "phone",
        platform: "android",
        paired_at: now - 9 * DAY,
        state: "online",
        path: "direct",
        rtt_ms: 21,
        last_seen: now,
        status: { battery_percent: 64, charging: false, network: "wifi", updated_at: now - 40_000 },
        capabilities: clone(android),
        disabled_capabilities: [],
        addresses: ["192.0.2.27"],
      },
      {
        id: fakeDeviceId("tablet"),
        name: "MatePad 11.5 S",
        device_type: "tablet",
        platform: "android",
        paired_at: now - 9 * DAY + 4 * MINUTE,
        state: "offline",
        path: null,
        rtt_ms: null,
        last_seen: now - 2 * HOUR - 17 * MINUTE,
        status: { battery_percent: 38, charging: false, network: "wifi", updated_at: now - 2 * HOUR - 17 * MINUTE },
        capabilities: clone(android),
        disabled_capabilities: [],
        addresses: [],
      },
      {
        id: fakeDeviceId("laptop"),
        name: "ThinkPad X1",
        device_type: "laptop",
        platform: "linux",
        paired_at: now - 6 * DAY,
        state: "connecting",
        path: null,
        rtt_ms: null,
        last_seen: now - 14 * MINUTE,
        status: { battery_percent: 91, charging: true, network: "wifi", updated_at: now - 14 * MINUTE },
        capabilities: clone(computer),
        disabled_capabilities: [],
        addresses: [],
      },
    ];

    this.nearbyFixtures = [
      { ...this.nearbyOf(this.paired[0]!), realPlatform: "android", outcome: "accept", appearsAtMs: 0 },
      {
        id: fakeDeviceId("den"),
        name: "Den desktop",
        device_type: "desktop",
        paired: false,
        realPlatform: "linux",
        outcome: "accept",
        appearsAtMs: MOCK_TIMING.discoveryMs[0],
      },
      {
        id: fakeDeviceId("old-laptop"),
        name: "Old Inspiron",
        device_type: "laptop",
        paired: false,
        realPlatform: "windows",
        outcome: "unreachable",
        appearsAtMs: MOCK_TIMING.discoveryMs[1],
      },
    ];

    if (options.scenario === "empty") {
      this.paired = [];
      this.nearbyFixtures = [];
    }

    const simulate = options.simulate ?? true;
    this.phase2 =
      this.hasPhase2 && options.scenario !== "empty"
        ? new MockPhase2({
            random: this.random,
            selfId: () => this.self.id,
            platform,
            simulate,
            emit: (event, payload) => this.emit(event, payload),
            log: (level, message) => this.log(level, message),
            after: (ms, fn) => this.after(ms, fn),
            device: (id) => this.findPaired(id),
          })
        : null;

    // Discovery: unpaired devices show up a moment after start.
    for (const ms of MOCK_TIMING.discoveryMs) {
      this.after(ms, () => this.emit("nearby_changed", this.visibleNearby()));
    }

    // The Linux laptop reconnects: first through a relay, then on a direct path.
    this.after(MOCK_TIMING.laptopRelayAtMs, () => {
      const before = this.findPaired(fakeDeviceId("laptop"))?.last_seen ?? null;
      this.patchDevice(fakeDeviceId("laptop"), { state: "online", path: "relay", rtt_ms: 74, last_seen: Date.now() });
      this.log("info", "ThinkPad X1 connected through a relay");
      this.phase2?.onDeviceOnline(fakeDeviceId("laptop"), before);
    });
    this.after(MOCK_TIMING.laptopDirectAtMs, () => {
      const laptop = this.findPaired(fakeDeviceId("laptop"));
      if (laptop?.state !== "online") return;
      this.patchDevice(laptop.id, { path: "direct", rtt_ms: 9 });
      this.log("info", "ThinkPad X1 switched to a direct path");
    });

    if (simulate) {
      this.tickTimer = setInterval(() => this.tick(), MOCK_TIMING.tickMs);
    }

    this.after(0, () => {
      this.log("info", `Hub started as "${this.self.name}" (mock backend, nothing is sent over the network)`);
      this.log("info", "Listening for devices on the local network");
      this.log("debug", `Device ID ${this.self.id}`);
    });
  }

  /** Stop every timer. The UI never calls this; tests do. */
  dispose(): void {
    if (this.tickTimer) clearInterval(this.tickTimer);
    for (const t of this.timers) clearTimeout(t);
    this.timers.clear();
    for (const record of this.sessions.values()) record.timers.forEach(clearTimeout);
    this.phase2?.dispose();
    this.listeners.clear();
  }

  // ------------------------------------------------------------ commands

  async get_self(): Promise<SelfInfo> {
    if (this.startDelayMs > 0) await new Promise<void>((resolve) => this.after(this.startDelayMs, resolve));
    if (this.failStart) throw new HubError("Could not open this device's key store. Another copy of AxiHub may be using it.", "storage");
    return clone(this.self);
  }

  async list_paired(): Promise<PairedDevice[]> {
    return clone(this.paired);
  }

  async list_nearby(): Promise<NearbyDevice[]> {
    return this.visibleNearby();
  }

  async set_pairing_open(open: boolean): Promise<void> {
    if (this.pairingOpen === open) return;
    this.pairingOpen = open;
    this.log("debug", open ? "Pairing open: accepting pairing requests" : "Pairing closed");
  }

  async get_pairing_open(): Promise<boolean> {
    return this.pairingOpen;
  }

  async pair_with_nearby(device_id: DeviceId): Promise<PairingSession> {
    const fixture = this.visibleFixtures().find((d) => d.id === device_id);
    if (!fixture) throw new HubError("That device is no longer on this network.", "not_found");
    if (fixture.paired || this.findPaired(device_id)) throw new HubError(`${fixture.name} is already paired.`, "invalid_argument");
    const active = this.activeSessionFor(device_id);
    if (active) return clone(active.session);

    const outcome = this.takeOutcome(fixture.outcome);
    const record = this.createSession(
      { id: fixture.id, name: fixture.name, device_type: fixture.device_type },
      "outgoing",
      "code",
      outcome,
      fixture.realPlatform,
    );
    this.log("info", `Pairing with ${fixture.name} by confirmation code`);

    this.sessionTimer(record, MOCK_TIMING.connectMs, () => {
      if (record.outcome === "unreachable") {
        this.setStage(record, "failed", `could not reach ${fixture.name}; check that both devices are on the same network`);
        return;
      }
      record.session.code = randomCode(this.random);
      this.setStage(record, "awaiting_confirmation");
    });
    return clone(record.session);
  }

  async create_pairing_offer(): Promise<PairingOffer> {
    const expires_at = Date.now() + PAIRING_OFFER_TTL_MS;
    const token = `axihub0:${this.self.id}:${randomBase32(26, this.random)}:${Math.floor(expires_at / 1000)}:${this.self.name}`;
    this.offer = { token, expires_at };
    this.log("debug", "Created a pairing offer, valid for two minutes");
    return clone(this.offer);
  }

  async cancel_pairing_offer(): Promise<void> {
    if (this.offer) this.log("debug", "Pairing offer withdrawn");
    this.offer = null;
  }

  async accept_pairing_token(token: string): Promise<PairingSession> {
    // The core removes all whitespace before parsing, so a wrapped token still works.
    const trimmed = token.replace(/\s+/g, "");
    if (!MOCK_TOKEN_PATTERN.test(trimmed)) {
      throw new HubError("This is not an AxiHub pairing code. Copy the whole code from the other device and try again.", "invalid_argument");
    }
    if (this.offer && trimmed === this.offer.token.replace(/\s+/g, "")) {
      throw new HubError("This is this device's own pairing code. Paste it on the other device instead.", "invalid_argument");
    }
    const peerId = fakeDeviceId(`token:${trimmed}`);
    if (this.findPaired(peerId)) throw new HubError("That device is already paired.", "invalid_argument");
    const outcome = this.takeOutcome("accept");
    // The token identifies the device; its name is learned once it answers.
    const record = this.createSession(
      { id: peerId, name: "Device from pairing code", device_type: "laptop" },
      "outgoing",
      "token",
      outcome,
      "linux",
    );
    this.log("info", "Pairing with a device from a pasted pairing code");

    this.sessionTimer(record, MOCK_TIMING.connectMs, () => {
      if (record.outcome === "unreachable") {
        this.setStage(record, "failed", "could not reach the device that made this code; it may have expired or gone offline");
        return;
      }
      record.session.peer = { id: peerId, name: "Garage laptop", device_type: "laptop" };
      // The other side already showed the code, so only its owner has to confirm.
      this.setStage(record, "waiting_for_peer");
      this.schedulePeerAnswer(record);
    });
    return clone(record.session);
  }

  async confirm_pairing(session_id: string, accept: boolean): Promise<void> {
    const record = this.sessions.get(session_id);
    if (!record) throw new HubError("This pairing request no longer exists.", "not_found");
    const { session } = record;
    if (session.stage !== "awaiting_confirmation") {
      if (isTerminalStage(session.stage)) throw new HubError("This pairing request has already ended.", "not_found");
      throw new HubError("This pairing request is not waiting for an answer.", "invalid_argument");
    }
    if (!accept) {
      this.setStage(record, "declined", null);
      this.log("info", `Declined pairing with ${session.peer.name}`);
      return;
    }
    if (session.direction === "incoming" && session.method === "token") {
      // The other device proved itself with this device's token, so there is nothing left to wait for.
      this.completePairing(record);
      return;
    }
    this.setStage(record, "waiting_for_peer");
    if (session.direction === "incoming" && record.outcome === "accept") {
      // They asked, so they have already said yes on their side; finish quickly.
      this.sessionTimer(record, 700, () => this.completePairing(record));
      return;
    }
    this.schedulePeerAnswer(record);
  }

  async cancel_pairing(session_id: string): Promise<void> {
    const record = this.sessions.get(session_id);
    if (!record || isTerminalStage(record.session.stage)) throw new HubError("This pairing request has already ended.", "not_found");
    this.setStage(record, "cancelled", null);
    this.log("info", `Cancelled pairing with ${record.session.peer.name}`);
  }

  async list_pairing_sessions(): Promise<PairingSession[]> {
    return [...this.sessions.values()].filter((r) => !isTerminalStage(r.session.stage)).map((r) => clone(r.session));
  }

  async unpair(device_id: DeviceId): Promise<void> {
    const device = this.findPaired(device_id);
    if (!device) throw new HubError("That device is not paired.", "not_found");
    this.paired = this.paired.filter((d) => d.id !== device_id);
    const fixture = this.nearbyFixtures.find((d) => d.id === device_id);
    if (fixture) fixture.paired = false;
    this.log("info", `Unpaired ${device.name}${device.state === "online" ? " and told it so" : "; it will be told when it is next reachable"}`);
    this.emit("paired_changed", clone(this.paired));
    this.emit("nearby_changed", this.visibleNearby());
  }

  async set_capability_enabled(device_id: DeviceId, capability_id: string, enabled: boolean): Promise<void> {
    const device = this.findPaired(device_id);
    if (!device) throw new HubError("That device is not paired.", "not_found");
    if (!device.capabilities.some((c) => c.id === capability_id)) {
      throw new HubError(`${device.name} does not offer "${capability_id}".`, "invalid_argument");
    }
    const disabled = new Set(device.disabled_capabilities);
    if (enabled) disabled.delete(capability_id);
    else disabled.add(capability_id);
    this.patchDevice(device_id, { disabled_capabilities: [...disabled] });
    this.log("info", `${enabled ? "Enabled" : "Disabled"} ${capability_id} for ${device.name}`);
  }

  async ping(device_id: DeviceId): Promise<PingResult> {
    const device = this.findPaired(device_id);
    if (!device) throw new HubError("That device is not paired.", "not_found");
    if (device.state === "offline") throw new HubError(`${device.name} is offline.`, "unreachable");
    if (device.state === "connecting" || !device.path) throw new HubError(`${device.name} is still connecting. Try again in a moment.`, "unreachable");
    const base = device.path === "direct" ? 14 : 68;
    const rtt = Math.max(1, Math.round(base * (0.7 + this.random() * 0.6)));
    await new Promise<void>((resolve) => this.after(rtt + 60, resolve));
    const current = this.findPaired(device_id);
    if (!current || current.state !== "online" || !current.path) throw new HubError(`${device.name} stopped responding.`, "unreachable");
    this.patchDevice(device_id, { rtt_ms: rtt, last_seen: Date.now() });
    this.log("debug", `Ping ${current.name}: ${rtt} ms over a ${current.path === "direct" ? "direct" : "relayed"} path`);
    return { rtt_ms: rtt, path: current.path };
  }

  async get_settings(): Promise<Settings> {
    return clone(this.settings);
  }

  async update_settings(patch: Partial<Settings>): Promise<Settings> {
    const next = { ...this.settings, ...patch };
    if (patch.device_name !== undefined) {
      const name = patch.device_name.trim();
      if (!name) throw new HubError("The device name cannot be empty.", "invalid_argument");
      if (name.length > 48) throw new HubError("Keep the device name to 48 characters or fewer.", "invalid_argument");
      next.device_name = name;
    }
    const nameChanged = next.device_name !== this.settings.device_name;
    if (patch.start_at_login !== undefined && patch.start_at_login !== this.settings.start_at_login) {
      this.log("info", `Start at login ${patch.start_at_login ? "on" : "off"} (mock: not applied to the system)`);
    }
    if (patch.local_network_only !== undefined && patch.local_network_only !== this.settings.local_network_only) {
      this.log("info", patch.local_network_only ? "Local network only: relays and internet lookups are off" : "Relays and internet lookups are on");
      this.applyLocalOnly(patch.local_network_only);
    }
    this.settings = next;
    if (nameChanged) {
      this.self = { ...this.self, name: next.device_name };
      this.log("info", `Renamed this device to "${next.device_name}"`);
      this.emit("self_changed", clone(this.self));
    }
    return clone(this.settings);
  }

  async export_logs(): Promise<string> {
    const day = new Date().toISOString().slice(0, 10);
    const path =
      this.self.platform === "windows"
        ? `C:\\Users\\you\\AppData\\Local\\AxiHub\\logs\\axihub-${day}.log`
        : `/home/you/.local/state/axihub/logs/axihub-${day}.log`;
    this.log("info", `Exported logs to ${path} (mock: no file written)`);
    return path;
  }

  async recent_logs(max: number): Promise<LogEntry[]> {
    return clone(max > 0 ? this.logBuffer.slice(-max) : this.logBuffer);
  }

  // ------------------------------------------------------------ phase 2 (see phase2.ts)

  private p2(): MockPhase2 {
    if (!this.phase2) throw new HubError("This is not available yet: the simulated hub was started without phase 2.", "failed");
    return this.phase2;
  }

  async send_clipboard(device_id: DeviceId | null): Promise<void> {
    return this.p2().send_clipboard(device_id);
  }
  async get_clipboard_settings(): Promise<ClipboardSettings> {
    return this.p2().get_clipboard_settings();
  }
  async update_clipboard_settings(patch: Partial<ClipboardSettings>): Promise<ClipboardSettings> {
    return this.p2().update_clipboard_settings(patch);
  }
  async get_last_clipboard(): Promise<ClipboardContent | null> {
    return this.p2().get_last_clipboard();
  }
  async list_notifications(
    source: DeviceId,
    state: NotificationListState,
    before_seq: number | null,
    limit: number,
    query: string | null,
    app_id: string | null,
  ): Promise<NotificationItem[]> {
    return this.p2().list_notifications(source, state, before_seq, limit, query, app_id);
  }
  async notification_action(source: DeviceId, key: string, action_id: string, text: string | null): Promise<void> {
    return this.p2().notification_action(source, key, action_id, text);
  }
  async notification_dismiss(source: DeviceId, key: string): Promise<void> {
    return this.p2().notification_dismiss(source, key);
  }
  async list_notification_history_apps(source: DeviceId): Promise<HistoryApp[]> {
    return this.p2().list_notification_history_apps(source);
  }
  async get_notification_icon(_hash: string): Promise<string | null> {
    return this.p2().get_notification_icon();
  }
  async notification_icon_url(hash: string): Promise<string | null> {
    return this.p2().notification_icon_url(hash);
  }
  async clear_notification_history(source: DeviceId | null): Promise<void> {
    return this.p2().clear_notification_history(source);
  }
  async get_notification_settings(): Promise<NotificationSettings> {
    return this.p2().get_notification_settings();
  }
  async update_notification_settings(patch: Partial<NotificationSettings>): Promise<NotificationSettings> {
    return this.p2().update_notification_settings(patch);
  }
  async send_files(device_id: DeviceId, paths: string[]): Promise<Transfer> {
    return this.p2().send_files(device_id, paths);
  }
  async accept_transfer(id: string): Promise<void> {
    return this.p2().accept_transfer(id);
  }
  async decline_transfer(id: string): Promise<void> {
    return this.p2().decline_transfer(id);
  }
  async cancel_transfer(id: string): Promise<void> {
    return this.p2().cancel_transfer(id);
  }
  async list_transfers(): Promise<Transfer[]> {
    return this.p2().list_transfers();
  }
  async clear_finished_transfers(): Promise<number> {
    return this.p2().clear_finished_transfers();
  }
  async get_file_settings(): Promise<FileSettings> {
    return this.p2().get_file_settings();
  }
  async update_file_settings(patch: Partial<FileSettings>): Promise<FileSettings> {
    return this.p2().update_file_settings(patch);
  }
  async send_link(device_id: DeviceId, text: string): Promise<void> {
    return this.p2().send_link(device_id, text);
  }
  async ring(device_id: DeviceId): Promise<void> {
    return this.p2().ring(device_id);
  }
  async stop_ring(device_id: DeviceId): Promise<void> {
    return this.p2().stop_ring(device_id);
  }

  async on<E extends HubEventName>(event: E, handler: (payload: HubEvents[E]) => void): Promise<Unsubscribe> {
    let set = this.listeners.get(event);
    if (!set) {
      set = new Set();
      this.listeners.set(event, set);
    }
    set.add(handler as Handler<HubEventName>);
    return () => set.delete(handler as Handler<HubEventName>);
  }

  // ------------------------------------------------------------ mock controls (not in the contract)

  /** A request from another device. Refused without asking when pairing is closed, as the contract says. */
  simulateIncomingRequest(method: "code" | "token" = "code"): PairingSession | null {
    const peer: PairingPeer = { id: fakeDeviceId(`incoming-${this.sessionCounter}`), name: "Pixel 8 (test)", device_type: "phone" };
    if (!this.pairingOpen) {
      this.log("info", `Refused a pairing request from ${peer.name}: pairing is closed`);
      return null;
    }
    if (method === "token" && !this.offer) {
      this.log("warn", `Refused a pairing request from ${peer.name}: no pairing code is on screen`);
      return null;
    }
    const record = this.createSession(peer, "incoming", method, this.takeOutcome("accept"), "android");
    // A token is single use.
    if (method === "token") this.offer = null;
    record.session.code = method === "code" ? randomCode(this.random) : null;
    this.log("info", method === "code" ? `${peer.name} wants to pair` : `${peer.name} scanned this device's pairing code`);
    this.setStage(record, "awaiting_confirmation");
    return clone(record.session);
  }

  /** Overrides how the other side answers the next pairing attempt. */
  setNextOutcome(outcome: PeerOutcome | null): void {
    this.nextOutcome = outcome;
  }

  getNextOutcome(): PeerOutcome | null {
    return this.nextOutcome;
  }

  /** Ends every unfinished session as expired now, instead of after 90 seconds. */
  expireActiveSessions(): void {
    for (const record of this.sessions.values()) {
      if (!isTerminalStage(record.session.stage)) this.expire(record);
    }
  }

  /** Takes an online device offline or brings an offline one back. */
  toggleOnline(device_id: DeviceId): void {
    const device = this.findPaired(device_id);
    if (!device) return;
    if (device.state === "offline") {
      const lastSeen = device.last_seen;
      this.patchDevice(device_id, { state: "connecting" });
      this.after(MOCK_TIMING.firstConnectMs, () => {
        this.patchDevice(device_id, { state: "online", path: "direct", rtt_ms: 16, last_seen: Date.now() });
        this.log("info", `${device.name} connected on a direct path`);
        this.phase2?.onDeviceOnline(device_id, lastSeen);
      });
    } else {
      this.patchDevice(device_id, { state: "offline", path: null, rtt_ms: null, last_seen: Date.now() });
      this.log("info", `${device.name} went offline`);
      this.phase2?.onDeviceOffline(device_id);
    }
  }

  /** Hides every unpaired nearby device, to see the empty state. */
  setNearbyHidden(hidden: boolean): void {
    this.nearbyHidden = hidden;
    this.emit("nearby_changed", this.visibleNearby());
  }

  isNearbyHidden(): boolean {
    return this.nearbyHidden;
  }

  // ------------------------------------------------------------ internals

  private after(ms: number, fn: () => void): ReturnType<typeof setTimeout> {
    const t = setTimeout(() => {
      this.timers.delete(t);
      fn();
    }, ms);
    this.timers.add(t);
    return t;
  }

  private emit<E extends HubEventName>(event: E, payload: HubEvents[E]): void {
    const set = this.listeners.get(event);
    if (!set) return;
    for (const handler of [...set]) handler(clone(payload));
  }

  private log(level: LogLevel, message: string): void {
    const entry: LogEntry = { time: Date.now(), level, message };
    this.logBuffer.push(entry);
    if (this.logBuffer.length > LOG_BUFFER) this.logBuffer.shift();
    this.emit("log", entry);
  }

  private nearbyOf(device: PairedDevice): NearbyDevice {
    return { id: device.id, name: device.name, device_type: device.device_type, platform: device.platform, paired: true };
  }

  private visibleFixtures(): NearbyFixture[] {
    const elapsed = Date.now() - this.startedAt;
    return this.nearbyFixtures.filter((d) => {
      if (d.appearsAtMs > elapsed) return false;
      if (this.nearbyHidden && !d.paired) return false;
      if (d.paired) return this.findPaired(d.id)?.state === "online" && this.findPaired(d.id)?.path === "direct";
      return true;
    });
  }

  private visibleNearby(): NearbyDevice[] {
    return this.visibleFixtures().map(({ id, name, device_type, paired, realPlatform }) => ({
      id,
      name,
      device_type,
      // The LAN advertisement does not carry the platform; it is known once the device is paired.
      platform: paired ? realPlatform : null,
      paired,
    }));
  }

  private findPaired(id: DeviceId): PairedDevice | undefined {
    return this.paired.find((d) => d.id === id);
  }

  private patchDevice(id: DeviceId, patch: Partial<PairedDevice>): void {
    let changed = false;
    this.paired = this.paired.map((d) => {
      if (d.id !== id) return d;
      changed = true;
      return { ...d, ...patch };
    });
    if (changed) this.emit("paired_changed", clone(this.paired));
  }

  private takeOutcome(fallback: PeerOutcome): PeerOutcome {
    const outcome = this.nextOutcome ?? fallback;
    this.nextOutcome = null;
    return outcome;
  }

  private activeSessionFor(peerId: DeviceId): SessionRecord | undefined {
    for (const record of this.sessions.values()) {
      if (record.session.peer.id === peerId && !isTerminalStage(record.session.stage)) return record;
    }
    return undefined;
  }

  private createSession(
    peer: PairingPeer,
    direction: PairingSession["direction"],
    method: PairingSession["method"],
    outcome: PeerOutcome,
    platform: Platform | null,
  ): SessionRecord {
    this.sessionCounter += 1;
    const session: PairingSession = {
      session_id: `mock-session-${this.sessionCounter}`,
      peer,
      direction,
      method,
      stage: "connecting",
      code: null,
      error: null,
      expires_at: Date.now() + PAIRING_SESSION_TIMEOUT_MS,
    };
    const record: SessionRecord = { session, outcome, platform, timers: [] };
    this.sessions.set(session.session_id, record);
    this.sessionTimer(record, PAIRING_SESSION_TIMEOUT_MS, () => this.expire(record));
    if (direction === "outgoing") this.emit("pairing_changed", clone(session));
    return record;
  }

  private sessionTimer(record: SessionRecord, ms: number, fn: () => void): void {
    const t = setTimeout(() => {
      if (isTerminalStage(record.session.stage)) return;
      fn();
    }, ms);
    record.timers.push(t);
  }

  private setStage(record: SessionRecord, stage: PairingStage, error: string | null = null): void {
    record.session = { ...record.session, stage, error };
    if (isTerminalStage(stage)) {
      record.timers.forEach(clearTimeout);
      record.timers = [];
      if (stage === "failed" && error) this.log("warn", error);
    }
    this.emit("pairing_changed", clone(record.session));
  }

  private expire(record: SessionRecord): void {
    this.setStage(record, "expired", "nobody answered within 90 seconds");
    this.log("info", `Pairing with ${record.session.peer.name} expired`);
  }

  private schedulePeerAnswer(record: SessionRecord): void {
    this.sessionTimer(record, MOCK_TIMING.peerAnswerMs, () => {
      switch (record.outcome) {
        case "accept":
          this.completePairing(record);
          break;
        case "decline":
          this.setStage(record, "declined", "declined on the other device");
          this.log("info", `${record.session.peer.name} declined pairing`);
          break;
        case "unreachable":
          this.setStage(record, "failed", `lost the connection to ${record.session.peer.name}`);
          break;
        case "no_answer":
          // Nothing happens; the session expires after 90 seconds.
          break;
      }
    });
  }

  private completePairing(record: SessionRecord): void {
    const { peer } = record.session;
    const now = Date.now();
    const device: PairedDevice = {
      id: peer.id,
      name: peer.name,
      device_type: peer.device_type,
      platform: record.platform,
      paired_at: now,
      state: "connecting",
      path: null,
      rtt_ms: null,
      last_seen: now,
      status: null,
      capabilities: [],
      disabled_capabilities: [],
      addresses: [],
    };
    this.paired = [...this.paired.filter((d) => d.id !== peer.id), device];
    const fixture = this.nearbyFixtures.find((d) => d.id === peer.id);
    if (fixture) fixture.paired = true;
    this.setStage(record, "paired");
    this.log("info", `Paired with ${peer.name}`);
    this.emit("paired_changed", clone(this.paired));
    this.emit("nearby_changed", this.visibleNearby());

    // The first hello brings its capabilities and status.
    this.after(MOCK_TIMING.firstConnectMs, () => {
      const hasBattery = peer.device_type !== "desktop";
      this.patchDevice(peer.id, {
        state: "online",
        path: "direct",
        rtt_ms: 12,
        last_seen: Date.now(),
        capabilities: peer.device_type === "phone" || peer.device_type === "tablet" ? androidCapabilities(this.hasPhase2) : computerCapabilities(this.hasPhase2),
        status: {
          battery_percent: hasBattery ? 77 : null,
          charging: hasBattery ? false : null,
          network: peer.device_type === "desktop" ? "ethernet" : "wifi",
          updated_at: Date.now(),
        },
      });
      this.log("info", `${peer.name} connected on a direct path`);
    });
  }

  private applyLocalOnly(localOnly: boolean): void {
    // With relays off, a device reachable only through a relay drops off.
    for (const device of this.paired) {
      if (localOnly && device.path === "relay") {
        this.patchDevice(device.id, { state: "offline", path: null, rtt_ms: null, last_seen: Date.now() });
        this.log("info", `${device.name} disconnected: it was reachable only through a relay`);
        this.phase2?.onDeviceOffline(device.id);
      }
    }
  }

  private tick(): void {
    this.tickCount += 1;
    const now = Date.now();
    let changed = false;
    this.paired = this.paired.map((d) => {
      if (d.state !== "online") return d;
      const next = { ...d, last_seen: now };
      if (d.rtt_ms !== null) {
        const base = d.path === "direct" ? 16 : 70;
        next.rtt_ms = Math.max(1, Math.round(base * (0.75 + this.random() * 0.5)));
      }
      const s = d.status;
      if (s && s.battery_percent !== null) {
        let percent = s.battery_percent;
        let charging = s.charging;
        if (charging) percent = Math.min(100, percent + 1);
        else if (this.tickCount % 3 === 0) percent = Math.max(1, percent - 1);
        if (!charging && percent <= 15) charging = true; // plugged in
        if (charging && percent >= 100 && this.tickCount % 10 === 0) charging = false; // unplugged when full
        if (percent !== s.battery_percent || charging !== s.charging) {
          next.status = { ...s, battery_percent: percent, charging, updated_at: now };
        }
      }
      changed = true;
      return next;
    });
    if (changed) this.emit("paired_changed", clone(this.paired));
  }
}

export function isMockHub(api: HubApi): api is MockHub {
  return api instanceof MockHub;
}
