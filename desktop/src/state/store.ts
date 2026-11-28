/**
 * Holds what the UI shows, fed by the hub's events. Every event carries the full
 * current value, so the store replaces rather than merges. React reads it
 * through useSyncExternalStore (see hub.tsx).
 *
 * Phase 2 and phase 3 state is loaded only for what this device's hub implements (its own capabilities
 * from get_self). A backend without them is never asked, so the app starts and runs exactly as before;
 * those areas then show as not available yet.
 *
 * Phase 3 keeps what the device pages and the desk need at a glance: each phone's first page of
 * conversations (unread counts, the Messages card, the desk's texts), its calls in progress and recent
 * call history (missed calls not yet seen), what plays on each device, this run's last clipboard
 * exchange per device, screen sessions, network health and the settings. Conversations, files and the
 * activity record are read by their views, which reload when a version counter here changes.
 */
import {
  errorMessage,
  isTerminalStage,
  type ActivityEntry,
  type CallInfo,
  type CallRecord,
  type ClipboardRecord,
  type MediaState,
  type NetworkHealth,
  type PhoneApps,
  type ScreenSession,
  type SimInfo,
  type SmsSendRequest,
  type SmsSettings,
  type SmsThread,
  type StorageSettings,
  type ClipboardContent,
  type ClipboardSettings,
  type DeviceId,
  type FileSettings,
  type HubApi,
  type HubEvents,
  type LogEntry,
  type NearbyDevice,
  type NotificationItem,
  type NotificationSettings,
  type PairedDevice,
  type PairingSession,
  type SelfInfo,
  type Settings,
  type Transfer,
  type Unsubscribe,
} from "../api/contract";
import { settledStateChanges } from "../lib/devices";
import { availability, selfSupports } from "../lib/features";
import { mergeLogs } from "../lib/logs";
import { applyChange } from "../lib/notifications";

/** The core keeps up to 5000 lines; so does the UI. */
export const LOG_LIMIT = 5000;
/** Active notifications loaded per device. */
export const ACTIVE_LIMIT = 100;
/** Links kept for the Files tab (this session only). */
export const LINK_LIMIT = 30;
/** Conversations kept per phone for counts, the Messages card and the desk (the paper pages through the rest). */
export const THREADS_HELD = 50;
/** Call history kept per phone for the missed-calls card and count. */
export const CALLS_HELD = 50;

export interface SessionEntry {
  session: PairingSession;
  /** When this UI first saw the session; orders sessions. The countdown uses the session's own `expires_at`. */
  first_seen: number;
}

/** A link sent or received during this session. The contract keeps no list of them, so the UI does. */
export interface LinkEntry {
  id: number;
  device: DeviceId;
  direction: "in" | "out";
  text: string;
  time: number;
}

export interface HubState {
  phase: "starting" | "ready" | "failed";
  startError: string | null;
  self: SelfInfo | null;
  settings: Settings | null;
  paired: PairedDevice[];
  nearby: NearbyDevice[];
  sessions: Record<string, SessionEntry>;
  /** The core's flag: incoming confirmation-code requests are considered. Mirrors `get_pairing_open`. */
  pairingOpen: boolean;
  logs: LogEntry[];
  /** Devices that changed while their tab was not open: their connection state settled, or something arrived from them. */
  unseen: Record<DeviceId, true>;

  // ---- phase 2 (null or empty when this device's hub does not implement it)
  clipboardSettings: ClipboardSettings | null;
  notificationSettings: NotificationSettings | null;
  fileSettings: FileSettings | null;
  /** The most recent clipboard content synced in either direction. */
  lastClipboard: ClipboardContent | null;
  /** Active notifications per source device, newest first. */
  activeNotifications: Record<DeviceId, NotificationItem[]>;
  /** Bumped when a device's stored history changed in bulk; history views reload when it changes. */
  historyVersion: Record<DeviceId, number>;
  transfers: Record<string, Transfer>;
  links: LinkEntry[];
  /** Devices this computer asked to ring, with when it began: from `ring_state_changed`. */
  ringing: Record<DeviceId, number>;
  /** Another device is ringing this computer. */
  incomingRing: { from: DeviceId; at: number } | null;

  // ---- phase 3 (empty when this device's hub does not implement it)
  networkHealth: NetworkHealth | null;
  smsSettings: SmsSettings | null;
  storageSettings: StorageSettings | null;
  /** Each phone's newest conversations, newest first. */
  smsThreads: Record<DeviceId, SmsThread[]>;
  /** Bumped when a phone's stored messages changed (any change); conversation views reload. */
  smsVersion: Record<DeviceId, number>;
  sims: Record<DeviceId, SimInfo[]>;
  /** Send requests made from this computer, by request id. */
  sends: Record<string, SmsSendRequest>;
  /** Calls in progress per phone. */
  calls: Record<DeviceId, CallInfo[]>;
  /** Each phone's newest call history. */
  callHistory: Record<DeviceId, CallRecord[]>;
  callHistoryVersion: Record<DeviceId, number>;
  /** When the Calls paper was last open per phone: missed calls after it count as new. */
  callsSeenAt: Record<DeviceId, number>;
  /** What plays on each device (only devices that reported). */
  media: Record<DeviceId, MediaState>;
  /** This run's last clipboard exchange per device. */
  lastCopied: Record<DeviceId, ClipboardRecord>;
  /** Screen sessions this computer views, by the device shown (the newest per device, ended ones kept). */
  screenSessions: Record<DeviceId, ScreenSession>;
  /** Bumped by activity_added; the activity view reloads. */
  activityVersion: number;
  /** Bumped when a device's notification apps changed there; the app modes view reloads. */
  remoteAppsVersion: Record<DeviceId, number>;
  /** Each phone's messaging and dialler apps: their notifications are left out while Messages and Calls show the same. */
  phoneApps: Record<DeviceId, PhoneApps>;
}

const initialState: HubState = {
  phase: "starting",
  startError: null,
  self: null,
  settings: null,
  paired: [],
  nearby: [],
  sessions: {},
  pairingOpen: false,
  logs: [],
  unseen: {},
  clipboardSettings: null,
  notificationSettings: null,
  fileSettings: null,
  lastClipboard: null,
  activeNotifications: {},
  historyVersion: {},
  transfers: {},
  links: [],
  ringing: {},
  incomingRing: null,
  networkHealth: null,
  smsSettings: null,
  storageSettings: null,
  smsThreads: {},
  smsVersion: {},
  sims: {},
  sends: {},
  calls: {},
  callHistory: {},
  callHistoryVersion: {},
  callsSeenAt: readSeen(),
  media: {},
  lastCopied: {},
  screenSessions: {},
  activityVersion: 0,
  remoteAppsVersion: {},
  phoneApps: {},
};

const SEEN_KEY = "axihub.calls.seen";

/** When each phone's Calls paper was last open (kept in the web view, per computer). */
function readSeen(): Record<DeviceId, number> {
  try {
    return JSON.parse(localStorage.getItem(SEEN_KEY) ?? "{}") as Record<DeviceId, number>;
  } catch {
    return {};
  }
}

type Listener = () => void;

export type NotificationEvent = HubEvents["notification_changed"];
export type SmsEvent = HubEvents["sms_changed"];
export type CallsEvent = HubEvents["calls_changed"];
export interface TransferEvent {
  transfer: Transfer;
  previous: Transfer | undefined;
}

export class HubStore {
  private state: HubState = initialState;
  private readonly listeners = new Set<Listener>();
  private unsubscribers: Unsubscribe[] = [];
  private viewing: DeviceId | null = null;
  private readonly sessionListeners = new Set<(s: PairingSession) => void>();
  private readonly notificationListeners = new Set<(e: NotificationEvent) => void>();
  private readonly transferListeners = new Set<(e: TransferEvent) => void>();
  private readonly linkListeners = new Set<(l: LinkEntry) => void>();
  private readonly smsListeners = new Set<(e: SmsEvent) => void>();
  private readonly callsListeners = new Set<(e: CallsEvent) => void>();
  private readonly activityListeners = new Set<(e: ActivityEntry) => void>();
  private readonly threadTimers = new Map<DeviceId, ReturnType<typeof setTimeout>>();
  private readonly loaded3 = new Set<string>();
  private readonly activeLoaded = new Set<DeviceId>();
  private linkCounter = 0;

  constructor(readonly api: HubApi) {}

  getState = (): HubState => this.state;

  subscribe = (listener: Listener): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  /** Called for every pairing_changed event, after the store has updated. */
  onSession(listener: (s: PairingSession) => void): () => void {
    this.sessionListeners.add(listener);
    return () => this.sessionListeners.delete(listener);
  }

  /** Called for every notification_changed event, after the store has updated. */
  onNotification(listener: (e: NotificationEvent) => void): () => void {
    this.notificationListeners.add(listener);
    return () => this.notificationListeners.delete(listener);
  }

  /** Called for every transfer_changed event, with the value before it. */
  onTransfer(listener: (e: TransferEvent) => void): () => void {
    this.transferListeners.add(listener);
    return () => this.transferListeners.delete(listener);
  }

  /** Called for every link received. */
  onLink(listener: (l: LinkEntry) => void): () => void {
    this.linkListeners.add(listener);
    return () => this.linkListeners.delete(listener);
  }

  /** Called for every sms_changed event, after the store has updated. */
  onSms(listener: (e: SmsEvent) => void): () => void {
    this.smsListeners.add(listener);
    return () => this.smsListeners.delete(listener);
  }

  /** Called for every calls_changed event, after the store has updated. */
  onCalls(listener: (e: CallsEvent) => void): () => void {
    this.callsListeners.add(listener);
    return () => this.callsListeners.delete(listener);
  }

  /** Called for every activity_added event. */
  onActivity(listener: (e: ActivityEntry) => void): () => void {
    this.activityListeners.add(listener);
    return () => this.activityListeners.delete(listener);
  }

  private set(patch: Partial<HubState>): void {
    this.state = { ...this.state, ...patch };
    for (const l of [...this.listeners]) l();
  }

  /** Subscribes to every event first, then loads the initial values, so nothing is missed in between. */
  async start(): Promise<void> {
    this.set({ phase: "starting", startError: null });
    try {
      this.stopEvents();
      const { api } = this;
      this.unsubscribers = await Promise.all([
        api.on("paired_changed", (paired) => this.applyPaired(paired)),
        api.on("nearby_changed", (nearby) => this.set({ nearby })),
        api.on("pairing_changed", (session) => this.applySession(session)),
        api.on("self_changed", (self) => this.set({ self })),
        api.on("log", (line) => this.appendLog(line)),
        api.on("clipboard_received", (e) => this.set({ lastClipboard: e.content })),
        api.on("notification_changed", (e) => this.applyNotification(e)),
        api.on("notification_history_changed", (e) => this.applyHistoryChanged(e.source)),
        api.on("transfer_changed", (t) => this.applyTransfer(t)),
        api.on("transfers_cleared", (e) => this.dropTransfers(e.ids)),
        api.on("link_received", (e) => this.applyLink(e.from, e.text)),
        api.on("ring_requested", (e) => this.set({ incomingRing: { from: e.from, at: Date.now() } })),
        api.on("ring_stopped", (e) => {
          if (!this.state.incomingRing || this.state.incomingRing.from === e.from) this.set({ incomingRing: null });
        }),
        api.on("ring_state_changed", (e) => this.setRinging(e.device_id, e.ringing)),
        api.on("network_health_changed", (networkHealth) => this.set({ networkHealth })),
        api.on("clipboard_exchanged", (r) => this.set({ lastCopied: { ...this.state.lastCopied, [r.device]: r } })),
        api.on("remote_notification_apps_changed", (e) => this.bump("remoteAppsVersion", e.source)),
        api.on("phone_apps_changed", (e) => void this.loadPhoneApps(e.source).catch(() => {})),
        api.on("activity_added", (e) => {
          this.set({ activityVersion: this.state.activityVersion + 1 });
          for (const l of [...this.activityListeners]) l(e);
        }),
        api.on("sms_changed", (e) => this.applySms(e)),
        api.on("sms_removed", (e) => this.smsChanged(e.source)),
        api.on("sms_history_changed", (e) => this.smsChanged(e.source)),
        api.on("sms_send_changed", (r) => this.set({ sends: { ...this.state.sends, [r.request_id]: r } })),
        api.on("calls_changed", (e) => this.applyCalls(e)),
        api.on("call_history_changed", (e) => {
          this.bump("callHistoryVersion", e.source);
          void this.loadCallHistory(e.source).catch(() => {});
        }),
        api.on("media_changed", (m) => this.set({ media: { ...this.state.media, [m.source]: m } })),
        api.on("screen_session_changed", (s) => {
          if (s.role === "viewer") this.set({ screenSessions: { ...this.state.screenSessions, [s.peer]: s } });
        }),
      ]);
      // get_self first: with the real backend it is also what (re)starts the core, so the rest can follow it.
      const self = await api.get_self();
      const [settings, paired, nearby, running, pairingOpen] = await Promise.all([
        api.get_settings(),
        api.list_paired(),
        api.list_nearby(),
        api.list_pairing_sessions(),
        api.get_pairing_open(),
      ]);
      // After a reload the core may still be in the middle of pairings: pick them up again.
      for (const session of running) this.applySession(session, false);
      this.set({ self, settings, paired, nearby, pairingOpen });
      // Phase 2 and 3 never hold up start-up, and a failure there leaves phase 1 working.
      await this.loadPhase2(self, paired);
      await this.loadPhase3(self, paired);
      this.set({ phase: "ready" });
    } catch (err) {
      this.set({ phase: "failed", startError: errorMessage(err) });
    }
  }

  private async loadPhase2(self: SelfInfo, paired: PairedDevice[]): Promise<void> {
    const { api } = this;
    const tasks: Promise<unknown>[] = [];
    if (selfSupports(self, "clipboard")) {
      tasks.push(Promise.all([api.get_clipboard_settings(), api.get_last_clipboard()]).then(([clipboardSettings, lastClipboard]) => this.set({ clipboardSettings, lastClipboard })));
    }
    if (selfSupports(self, "notifications")) {
      tasks.push(api.get_notification_settings().then((notificationSettings) => this.set({ notificationSettings })));
      for (const d of paired) tasks.push(this.loadActive(d, self));
    }
    if (selfSupports(self, "files")) {
      tasks.push(
        Promise.all([api.get_file_settings(), api.list_transfers()]).then(([fileSettings, list]) =>
          this.set({ fileSettings, transfers: Object.fromEntries(list.map((t) => [t.id, t])) }),
        ),
      );
    }
    const results = await Promise.allSettled(tasks);
    for (const r of results) if (r.status === "rejected") console.warn("AxiHub: could not load phase 2 state:", errorMessage(r.reason));
  }

  private async loadPhase3(self: SelfInfo, paired: PairedDevice[]): Promise<void> {
    const { api } = this;
    const tasks: Promise<unknown>[] = [];
    // Network health comes with every 0.6.0 core; an older one does not offer "sms" at all.
    if (selfSupports(self, "sms")) {
      tasks.push(api.get_network_health().then((networkHealth) => this.set({ networkHealth })));
      tasks.push(api.get_sms_settings().then((smsSettings) => this.set({ smsSettings })));
    }
    if (selfSupports(self, "storage")) tasks.push(api.get_storage_settings().then((storageSettings) => this.set({ storageSettings })));
    if (selfSupports(self, "media")) {
      tasks.push(
        api.list_media().then((list) => {
          const media: Record<DeviceId, MediaState> = {};
          for (const m of list) media[m.source] = m;
          this.set({ media });
        }),
      );
    }
    if (selfSupports(self, "screen")) {
      tasks.push(
        api.list_screen_sessions().then((list) => {
          const screenSessions: Record<DeviceId, ScreenSession> = {};
          for (const s of list) if (s.role === "viewer") screenSessions[s.peer] = s;
          this.set({ screenSessions });
        }),
      );
    }
    for (const d of paired) tasks.push(this.loadDevice3(d, self));
    const results = await Promise.allSettled(tasks);
    for (const r of results) if (r.status === "rejected") console.warn("AxiHub: could not load phase 3 state:", errorMessage(r.reason));
  }

  /** What a device page needs at a glance from a device: once per device and kind. */
  private async loadDevice3(device: PairedDevice, self: SelfInfo | null = this.state.self): Promise<void> {
    const tasks: Promise<unknown>[] = [];
    const once = (what: string) => {
      const k = `${device.id}:${what}`;
      if (this.loaded3.has(k)) return false;
      this.loaded3.add(k);
      return true;
    };
    if (selfSupports(self, "sms") && selfSupports(self, "clipboard") && once("clip")) {
      tasks.push(this.api.get_last_clipboard_for(device.id).then((r) => r && this.set({ lastCopied: { ...this.state.lastCopied, [device.id]: r } })));
    }
    const sms = availability(self, device, "sms");
    if ((sms.state === "ready" || sms.state === "off") && once("sms")) {
      tasks.push(this.loadThreads(device.id));
      tasks.push(this.loadSims(device.id));
    }
    const calls = availability(self, device, "calls");
    if ((calls.state === "ready" || calls.state === "off") && once("calls")) {
      tasks.push(this.api.list_calls(device.id).then((list) => this.set({ calls: { ...this.state.calls, [device.id]: list } })));
      tasks.push(this.loadCallHistory(device.id));
    }
    const line = (a: { state: string }) => a.state === "ready" || a.state === "off";
    if ((line(sms) || line(calls)) && once("apps")) tasks.push(this.loadPhoneApps(device.id));
    await Promise.allSettled(tasks);
  }

  /** A phone's messaging and dialler apps (`get_phone_apps`), at load and on `phone_apps_changed`. */
  async loadPhoneApps(source: DeviceId): Promise<void> {
    const apps = await this.api.get_phone_apps(source);
    this.set({ phoneApps: { ...this.state.phoneApps, [source]: apps } });
  }

  /** A phone's newest conversations (for counts, the Messages card and the desk). */
  async loadThreads(source: DeviceId): Promise<void> {
    const list = await this.api.list_sms_threads(source, null, null, THREADS_HELD, null);
    this.set({ smsThreads: { ...this.state.smsThreads, [source]: list } });
  }

  async loadSims(source: DeviceId): Promise<void> {
    const sims = await this.api.list_sms_sims(source);
    this.set({ sims: { ...this.state.sims, [source]: sims } });
  }

  async loadCallHistory(source: DeviceId): Promise<void> {
    const list = await this.api.list_call_history(source, null, null, CALLS_HELD, null);
    this.set({ callHistory: { ...this.state.callHistory, [source]: list } });
  }

  private bump(key: "smsVersion" | "callHistoryVersion" | "remoteAppsVersion", id: DeviceId): void {
    const cur = this.state[key];
    this.set({ [key]: { ...cur, [id]: (cur[id] ?? 0) + 1 } });
  }

  /** A phone's messages changed: views reload now, the held conversations a moment later (an import sends many). */
  private smsChanged(source: DeviceId): void {
    this.bump("smsVersion", source);
    clearTimeout(this.threadTimers.get(source));
    this.threadTimers.set(
      source,
      setTimeout(() => {
        this.threadTimers.delete(source);
        void this.loadThreads(source).catch(() => {});
        if (!this.state.sims[source]?.length) void this.loadSims(source).catch(() => {});
      }, 250),
    );
  }

  private applySms(e: SmsEvent): void {
    this.smsChanged(e.item.source);
    if (e.present) this.markUnseen(e.item.source);
    for (const l of [...this.smsListeners]) l(e);
  }

  private applyCalls(e: CallsEvent): void {
    this.set({ calls: { ...this.state.calls, [e.source]: e.calls } });
    for (const l of [...this.callsListeners]) l(e);
  }

  /** The Calls paper of a phone is open: its missed calls are seen. */
  markCallsSeen(source: DeviceId): void {
    const callsSeenAt = { ...this.state.callsSeenAt, [source]: Date.now() };
    this.set({ callsSeenAt });
    try {
      localStorage.setItem(SEEN_KEY, JSON.stringify(callsSeenAt));
    } catch {
      // The count then comes back after a restart; nothing else depends on it.
    }
  }

  setSmsSettings(smsSettings: SmsSettings): void {
    this.set({ smsSettings });
  }

  setStorageSettings(storageSettings: StorageSettings): void {
    this.set({ storageSettings });
  }

  /** Records a send request returned by send_sms (its events follow). */
  trackSend(r: SmsSendRequest): void {
    if (!this.state.sends[r.request_id]) this.set({ sends: { ...this.state.sends, [r.request_id]: r } });
  }

  /** Records a screen session returned by a command (its events may arrive before or after). */
  trackScreen(s: ScreenSession): void {
    const cur = this.state.screenSessions[s.peer];
    if (cur && cur.id === s.id) return;
    this.set({ screenSessions: { ...this.state.screenSessions, [s.peer]: s } });
  }

  /** Loads a device's active notifications once it is known to be a notification source. */
  private async loadActive(device: PairedDevice, self: SelfInfo | null = this.state.self): Promise<void> {
    const a = availability(self, device, "notifications");
    if (a.state === "no_core" || a.state === "no_peer") return;
    this.activeLoaded.add(device.id);
    const items = await this.api.list_notifications(device.id, "active", null, ACTIVE_LIMIT, null, null);
    this.set({ activeNotifications: { ...this.state.activeNotifications, [device.id]: items } });
  }

  stopEvents(): void {
    this.unsubscribers.forEach((u) => u());
    this.unsubscribers = [];
  }

  /** The device whose tab is open; its changes are never marked unseen. */
  setViewing(id: DeviceId | null): void {
    this.viewing = id;
    if (id && this.state.unseen[id]) {
      const { [id]: _seen, ...rest } = this.state.unseen;
      this.set({ unseen: rest });
    }
  }

  setSettings(settings: Settings): void {
    this.set({ settings });
  }

  setClipboardSettings(clipboardSettings: ClipboardSettings): void {
    this.set({ clipboardSettings });
  }

  setNotificationSettings(notificationSettings: NotificationSettings): void {
    this.set({ notificationSettings });
  }

  setFileSettings(fileSettings: FileSettings): void {
    this.set({ fileSettings });
  }

  /** After this computer sent its clipboard, show what was sent. */
  async refreshLastClipboard(): Promise<void> {
    this.set({ lastClipboard: await this.api.get_last_clipboard() });
  }

  /** Forgets the finished transfers. The core answers with a transfers_cleared event, which drops them from the list. Resolves to how many. */
  async clearFinishedTransfers(): Promise<number> {
    return this.api.clear_finished_transfers();
  }

  /** Removes transfers by id (the transfers_cleared event). */
  private dropTransfers(ids: string[]): void {
    const gone = new Set(ids);
    const transfers = Object.fromEntries(Object.entries(this.state.transfers).filter(([id]) => !gone.has(id)));
    if (Object.keys(transfers).length !== Object.keys(this.state.transfers).length) this.set({ transfers });
  }

  /** Records a transfer returned by a command (its events follow). */
  trackTransfer(transfer: Transfer): void {
    if (this.state.transfers[transfer.id]) return;
    this.set({ transfers: { ...this.state.transfers, [transfer.id]: transfer } });
  }

  private setRinging(id: DeviceId, on: boolean): void {
    if (on) {
      if (!this.state.ringing[id]) this.set({ ringing: { ...this.state.ringing, [id]: Date.now() } });
    } else if (this.state.ringing[id]) {
      const { [id]: _gone, ...rest } = this.state.ringing;
      this.set({ ringing: rest });
    }
  }

  clearIncomingRing(): void {
    this.set({ incomingRing: null });
  }

  addSentLink(device: DeviceId, text: string): void {
    this.pushLink({ id: ++this.linkCounter, device, direction: "out", text, time: Date.now() });
  }

  /** Opens or closes pairing in the core and mirrors the flag. Errors are the caller's to show. */
  async setPairingOpen(open: boolean): Promise<void> {
    await this.api.set_pairing_open(open);
    if (this.state.pairingOpen !== open) this.set({ pairingOpen: open });
  }

  /** Loads the core's buffered log, so a log view opened after start shows what happened before. */
  async loadLogHistory(): Promise<void> {
    const history = await this.api.recent_logs(0);
    this.set({ logs: mergeLogs(history, this.state.logs, LOG_LIMIT) });
  }

  /** Records a session returned by a command (the event may arrive before or after). */
  trackSession(session: PairingSession): void {
    this.applySession(session, false);
  }

  /** Forget finished sessions the user has dismissed. */
  dismissSession(sessionId: string): void {
    const entry = this.state.sessions[sessionId];
    if (!entry || !isTerminalStage(entry.session.stage)) return;
    const { [sessionId]: _gone, ...rest } = this.state.sessions;
    this.set({ sessions: rest });
  }

  private markUnseen(id: DeviceId): void {
    if (id === this.viewing || this.state.unseen[id]) return;
    if (!this.state.paired.some((d) => d.id === id)) return;
    this.set({ unseen: { ...this.state.unseen, [id]: true } });
  }

  private applyPaired(paired: PairedDevice[]): void {
    const changed = settledStateChanges(this.state.paired, paired);
    const ids = new Set(paired.map((d) => d.id));
    const unseen: Record<DeviceId, true> = {};
    for (const id of Object.keys(this.state.unseen)) if (ids.has(id)) unseen[id] = true;
    for (const id of changed) if (id !== this.viewing) unseen[id] = true;
    this.set({ paired, unseen });
    // A device paired now, or one whose first hello just said it is a notification source.
    if (this.state.phase === "ready" && selfSupports(this.state.self, "notifications")) {
      for (const d of paired) if (!this.activeLoaded.has(d.id)) void this.loadActive(d).catch(() => {});
    }
    // ... and one whose hello just said it has the phone line, or what else phase 3 shows.
    if (this.state.phase === "ready") for (const d of paired) void this.loadDevice3(d).catch(() => {});
  }

  private applySession(session: PairingSession, notify = true): void {
    const existing = this.state.sessions[session.session_id];
    // A command's return value can arrive after a newer event; never step a session backwards.
    if (existing && !notify && isTerminalStage(existing.session.stage)) return;
    if (existing && !notify && existing.session.stage !== "connecting" && session.stage === "connecting") return;
    const entry: SessionEntry = { session, first_seen: existing?.first_seen ?? Date.now() };
    this.set({ sessions: { ...this.state.sessions, [session.session_id]: entry } });
    if (notify) for (const l of [...this.sessionListeners]) l(session);
  }

  private applyNotification(e: NotificationEvent): void {
    const { item } = e;
    const list = this.state.activeNotifications[item.source] ?? [];
    const next = applyChange(list, item, { keepDismissed: false }).slice(0, ACTIVE_LIMIT);
    this.set({ activeNotifications: { ...this.state.activeNotifications, [item.source]: next } });
    if (e.is_new && !e.backfill && item.state === "active") this.markUnseen(item.source);
    for (const l of [...this.notificationListeners]) l(e);
  }

  private applyHistoryChanged(source: DeviceId): void {
    this.set({ historyVersion: { ...this.state.historyVersion, [source]: (this.state.historyVersion[source] ?? 0) + 1 } });
    const device = this.state.paired.find((d) => d.id === source);
    if (device) void this.loadActive(device).catch(() => {});
  }

  private applyTransfer(transfer: Transfer): void {
    const previous = this.state.transfers[transfer.id];
    this.set({ transfers: { ...this.state.transfers, [transfer.id]: transfer } });
    const changedState = previous?.state !== transfer.state;
    if (transfer.direction === "incoming" && changedState && (transfer.state === "offered" || transfer.state === "done" || transfer.state === "failed")) {
      this.markUnseen(transfer.peer);
    }
    for (const l of [...this.transferListeners]) l({ transfer, previous });
  }

  private applyLink(from: DeviceId, text: string): void {
    const link: LinkEntry = { id: ++this.linkCounter, device: from, direction: "in", text, time: Date.now() };
    this.pushLink(link);
    this.markUnseen(from);
    for (const l of [...this.linkListeners]) l(link);
  }

  private pushLink(link: LinkEntry): void {
    this.set({ links: [link, ...this.state.links].slice(0, LINK_LIMIT) });
  }

  private appendLog(line: LogEntry): void {
    const logs = this.state.logs.length >= LOG_LIMIT ? [...this.state.logs.slice(-(LOG_LIMIT - 1)), line] : [...this.state.logs, line];
    this.set({ logs });
  }
}

export function sessionList(sessions: HubState["sessions"]): SessionEntry[] {
  return Object.values(sessions).sort((a, b) => a.first_seen - b.first_seen);
}
