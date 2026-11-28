/**
 * MOCK BACKEND, phase 2: clipboard, notifications with history, files and links, ring.
 * Nothing here touches the clipboard, the file system or the network.
 *
 * It follows docs/09-phase2-contract.md where the contract states behaviour (newest first by
 * `seq`, `before_seq` paging, `no_history` items forgotten once dismissed, `off` apps never seen,
 * offline dismissals delivered on reconnect, backfill not presented as new, transfers reporting
 * progress at most four times a second, actions failing `unreachable` offline) and makes
 * plausible choices where it is silent; those are listed in README.md.
 */
import {
  HubError,
  isFinishedTransfer,
  type ClipboardContent,
  type ClipboardSettings,
  type DeviceId,
  type FileSettings,
  type HistoryApp,
  type HubEventName,
  type HubEvents,
  type LogLevel,
  type NotificationItem,
  type NotificationListState,
  type NotificationSettings,
  type PairedDevice,
  type Platform,
  type Transfer,
  type TransferItem,
} from "../contract";
import { fakeDeviceId, seededRandom } from "./ids";
import {
  MOCK_ICON_APPS,
  PHONE_ACTIVE,
  PHONE_APPS,
  PHONE_BACKFILL,
  PHONE_HISTORY,
  PHONE_NO_HISTORY_APP,
  PHONE_OFF_APP,
  PHONE_STREAM,
  TABLET_ACTIVE,
  TABLET_APPS,
  TABLET_BACKFILL,
  TABLET_HISTORY,
  type AppFixture,
  type NotificationTemplate,
} from "./notificationFixtures";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const MB = 1024 * 1024;

/** Timings, exported so tests can step through them. */
export const PHASE2_TIMING = {
  /** Transfer progress events: four a second at most (contract). */
  progressMs: 250,
  /** An outgoing transfer waits this long for the other side to accept. */
  acceptMs: 700,
  /** Replies and actions take this long to reach the phone. */
  actionMs: 450,
  /** The first clipboard content arrives, then more every `clipboardEveryMs`. */
  firstClipboardMs: 8_000,
  clipboardEveryMs: 75_000,
  /** A photo arrives from the phone, and a link. */
  incomingPhotoMs: 14_000,
  incomingLinkMs: 40_000,
  /** New notifications from the phone, every so often. */
  notificationEveryMs: [22_000, 38_000] as const,
  /** An incoming call turns into a missed call. */
  callRingsMs: 18_000,
  /** A device that was asked to ring is silenced by its owner after this long. */
  ringSilencedMs: 25_000,
  /** Speeds, bytes per second. */
  directRate: 22 * MB,
  relayRate: 2.4 * MB,
} as const;

export interface MockContext {
  random: () => number;
  selfId: () => DeviceId;
  platform: Platform;
  simulate: boolean;
  emit<E extends HubEventName>(event: E, payload: HubEvents[E]): void;
  log(level: LogLevel, message: string): void;
  after(ms: number, fn: () => void): ReturnType<typeof setTimeout>;
  device(id: DeviceId): PairedDevice | undefined;
}

interface TransferRecord {
  transfer: Transfer;
  timer: ReturnType<typeof setInterval> | null;
  /** Fails at this fraction (a file whose name says "fail"). */
  failAt: number | null;
}

function clone<T>(value: T): T {
  return structuredClone(value);
}

function hashOf(s: string): number {
  return Math.floor(seededRandom(s)() * 1_000_000);
}

/** A believable size for a file, from its name, stable across calls. */
export function mockFileSize(name: string): number {
  const r = seededRandom(`size:${name}`)();
  const ext = name.toLowerCase().split(".").pop() ?? "";
  const range: [number, number] = ["jpg", "jpeg", "heic"].includes(ext)
    ? [2.1 * MB, 4.8 * MB]
    : ext === "png"
      ? [0.4 * MB, 2 * MB]
      : ext === "pdf"
        ? [0.3 * MB, 6 * MB]
        : ["mp4", "mov", "mkv"].includes(ext)
          ? [60 * MB, 400 * MB]
          : ["zip", "7z"].includes(ext)
            ? [20 * MB, 120 * MB]
            : ["docx", "xlsx", "txt", "md"].includes(ext)
              ? [40 * 1024, 900 * 1024]
              : [0.2 * MB, 3 * MB];
  return Math.round(range[0] + r * (range[1] - range[0]));
}

function mimeOf(name: string): string | null {
  const ext = name.toLowerCase().split(".").pop() ?? "";
  const map: Record<string, string> = {
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    png: "image/png",
    heic: "image/heic",
    pdf: "application/pdf",
    mp4: "video/mp4",
    mov: "video/quicktime",
    zip: "application/zip",
    txt: "text/plain",
    docx: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  };
  return map[ext] ?? null;
}

function baseName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

/** The items a path stands for. A name without an extension is taken as a folder of photos. */
function itemsFor(path: string): TransferItem[] {
  const name = baseName(path);
  if (!/\.[a-z0-9]{1,5}$/i.test(name)) {
    const count = 4 + (hashOf(name) % 9);
    return Array.from({ length: count }, (_, i) => {
      const file = `${name}/IMG_${String(2000 + i).padStart(4, "0")}.jpg`;
      return { name: file, size: mockFileSize(file), mime: "image/jpeg" };
    });
  }
  return [{ name, size: mockFileSize(name), mime: mimeOf(name) }];
}

export class MockPhase2 {
  private clipboardSettings: ClipboardSettings = { auto_send: true, auto_apply: true, max_image_bytes: 10 * MB };
  private notificationSettings: NotificationSettings = { show_from_others: true, history_days: 30, silent_devices: [], allow_remote_app_modes: true };
  private fileSettings: FileSettings;
  private lastClipboard: ClipboardContent | null = null;

  /** Stored notifications per source: this device's copy of each device's history. */
  private notifications = new Map<DeviceId, NotificationItem[]>();
  private seq = new Map<DeviceId, number>();
  private apps = new Map<DeviceId, AppFixture[]>();
  /** Dismissals made while the source was offline, delivered on reconnect. */
  private pendingDismissals = new Map<DeviceId, string[]>();
  private keyCounter = 0;
  private streamIndex = 0;

  private transfers = new Map<string, TransferRecord>();
  private transferCounter = 0;
  private receivedNames = new Set<string>();
  private declineNext = false;
  private ringing = new Set<DeviceId>();

  constructor(private readonly ctx: MockContext) {
    this.fileSettings = {
      receive_dir: ctx.platform === "windows" ? "C:\\Users\\you\\Downloads\\AxiHub" : "/home/you/Downloads/AxiHub",
      auto_accept: true,
      open_links: false,
    };
    const now = Date.now();
    const phone = fakeDeviceId("phone");
    const tablet = fakeDeviceId("tablet");
    this.apps.set(phone, PHONE_APPS);
    this.apps.set(tablet, TABLET_APPS);
    this.seedHistory(phone, PHONE_HISTORY, PHONE_ACTIVE, 9, now, now);
    // The tablet has been offline for about two hours: its history stops there.
    this.seedHistory(tablet, TABLET_HISTORY, TABLET_ACTIVE, 6, now - 2 * HOUR - 17 * MINUTE, now);

    this.lastClipboard = {
      kind: "text",
      mime: "text/plain",
      text: "Gate B12, boarding 18:40",
      data_path: null,
      size: 24,
      origin: phone,
      time: now - 6 * MINUTE,
    };

    this.seedTransfers(phone, tablet, fakeDeviceId("laptop"), now);

    if (ctx.simulate) {
      ctx.after(PHASE2_TIMING.firstClipboardMs, () => this.clipboardTick());
      ctx.after(PHASE2_TIMING.incomingPhotoMs, () => this.simulateIncomingTransfer(phone, { names: ["PXL_20261113_174233.jpg"] }));
      ctx.after(PHASE2_TIMING.incomingLinkMs, () => this.simulateIncomingLink(phone));
      this.scheduleNotification();
    }
  }

  dispose(): void {
    for (const r of this.transfers.values()) if (r.timer) clearInterval(r.timer);
  }

  // ------------------------------------------------------------ fixtures

  private nextSeq(source: DeviceId): number {
    const n = (this.seq.get(source) ?? 0) + 1;
    this.seq.set(source, n);
    return n;
  }

  private appName(source: DeviceId, appId: string): string {
    return this.apps.get(source)?.find((a) => a.app_id === appId)?.app_name ?? appId;
  }

  private modeOf(source: DeviceId, appId: string) {
    return this.apps.get(source)?.find((a) => a.app_id === appId)?.mode ?? "sync";
  }

  private itemFrom(source: DeviceId, t: NotificationTemplate, time: number): NotificationItem {
    this.keyCounter += 1;
    return {
      source,
      key: `0|${t.app_id}|${this.keyCounter}|mock`,
      seq: 0,
      app_id: t.app_id,
      app_name: this.appName(source, t.app_id),
      title: t.title,
      text: t.text,
      time,
      icon: MOCK_ICON_APPS[t.app_id] ? `mock-icon:${t.app_id}` : null,
      actions: clone(t.actions),
      state: "active",
      dismissed_at: null,
    };
  }

  /** Days of dismissed history up to `until`, then the active ones just before it. */
  private seedHistory(source: DeviceId, history: NotificationTemplate[], active: NotificationTemplate[], days: number, until: number, now: number): void {
    const rnd = seededRandom(`history:${source}`);
    const items: NotificationItem[] = [];
    let t = 0;
    for (let d = days; d >= 0; d--) {
      const dayStart = new Date(until - d * DAY);
      dayStart.setHours(7, 0, 0, 0);
      const perDay = 4 + Math.floor(rnd() * 6);
      for (let i = 0; i < perDay; i++) {
        const time = dayStart.getTime() + Math.floor(rnd() * 15 * HOUR);
        if (time > until - 20 * MINUTE) continue;
        const template = history[t % history.length]!;
        t += 1;
        if (this.modeOf(source, template.app_id) !== "sync") continue;
        const item = this.itemFrom(source, template, time);
        item.state = "dismissed";
        item.dismissed_at = Math.min(until, time + Math.floor((2 + rnd() * 50) * MINUTE));
        items.push(item);
      }
    }
    active.forEach((template, i) => {
      items.push(this.itemFrom(source, template, until - (active.length - i) * 9 * MINUTE + Math.floor(rnd() * 4 * MINUTE)));
    });
    // seq follows the order of the last change: posting, or dismissal.
    items.sort((a, b) => (a.dismissed_at ?? a.time) - (b.dismissed_at ?? b.time));
    for (const item of items) item.seq = this.nextSeq(source);
    this.notifications.set(source, items.filter((i) => i.time <= now));
  }

  /** A transfer made elsewhere (phase 3: a copy from a device's files), kept in the list as it changes. */
  upsertTransfer(t: Transfer): void {
    const r = this.transfers.get(t.id);
    if (r) r.transfer = structuredClone(t);
    else this.transfers.set(t.id, { transfer: structuredClone(t), timer: null, failAt: null });
  }

  private seedTransfers(phone: DeviceId, tablet: DeviceId, laptop: DeviceId, now: number): void {
    const add = (t: Omit<Transfer, "id">) => {
      this.transferCounter += 1;
      const transfer = { id: `mock-transfer-${this.transferCounter}`, ...t };
      this.transfers.set(transfer.id, { transfer, timer: null, failAt: null });
    };
    const photo = itemsFor("IMG_20261112_184512.jpg");
    add({
      peer: phone,
      direction: "incoming",
      items: photo,
      bytes_total: photo[0]!.size,
      bytes_done: photo[0]!.size,
      state: "done",
      error: null,
      saved_paths: [this.savePath("IMG_20261112_184512.jpg")],
      started_at: now - 3 * HOUR,
      origin: "send",
    });
    const report = itemsFor("Quarterly report.pdf");
    add({
      peer: tablet,
      direction: "outgoing",
      items: report,
      bytes_total: report[0]!.size,
      bytes_done: Math.round(report[0]!.size * 0.38),
      state: "failed",
      error: "lost the connection to MatePad tablet",
      saved_paths: [],
      started_at: now - 2 * HOUR - 25 * MINUTE,
      origin: "send",
    });
    const folder = itemsFor("holiday-photos");
    const total = folder.reduce((s, i) => s + i.size, 0);
    add({
      peer: laptop,
      direction: "outgoing",
      items: folder,
      bytes_total: total,
      bytes_done: Math.round(total * 0.2),
      state: "cancelled",
      error: null,
      saved_paths: [],
      started_at: now - 26 * HOUR,
      origin: "send",
    });
  }

  private savePath(name: string): string {
    const sep = this.ctx.platform === "windows" ? "\\" : "/";
    let candidate = name;
    let n = 1;
    while (this.receivedNames.has(candidate)) {
      const dot = name.lastIndexOf(".");
      candidate = dot > 0 ? `${name.slice(0, dot)} (${n})${name.slice(dot)}` : `${name} (${n})`;
      n += 1;
    }
    this.receivedNames.add(candidate);
    return `${this.fileSettings.receive_dir}${sep}${candidate.replace(/\//g, sep)}`;
  }

  // ------------------------------------------------------------ helpers

  private requirePaired(id: DeviceId): PairedDevice {
    const device = this.ctx.device(id);
    if (!device) throw new HubError("That device is not paired.", "not_found");
    return device;
  }

  private requireOnline(id: DeviceId, what: string): PairedDevice {
    const device = this.requirePaired(id);
    if (device.state !== "online") throw new HubError(`${device.name} is ${device.state === "connecting" ? "still connecting" : "offline"}. ${what}`, "unreachable");
    return device;
  }

  private requireCapability(device: PairedDevice, id: string, title: string): void {
    if (!device.capabilities.some((c) => c.id === id)) throw new HubError(`${device.name} does not offer ${title}.`, "invalid_argument");
    if (device.disabled_capabilities.includes(id)) throw new HubError(`${title} is switched off for ${device.name}.`, "invalid_argument");
  }

  private enabledFor(id: DeviceId, cap: string): boolean {
    const device = this.ctx.device(id);
    return !!device && device.capabilities.some((c) => c.id === cap) && !device.disabled_capabilities.includes(cap);
  }

  private wait(ms: number): Promise<void> {
    return new Promise((resolve) => this.ctx.after(ms, resolve));
  }

  // ------------------------------------------------------------ clipboard

  async send_clipboard(device_id: DeviceId | null): Promise<void> {
    const targets = device_id ? [this.requireOnline(device_id, "Clipboard content is sent while it is online.")] : [];
    for (const t of targets) this.requireCapability(t, "clipboard", "clipboard sync");
    const now = Date.now();
    const text = `Copied on this computer at ${new Date(now).toTimeString().slice(0, 5)}`;
    this.lastClipboard = { kind: "text", mime: "text/plain", text, data_path: null, size: text.length, origin: this.ctx.selfId(), time: now };
    this.ctx.log("info", device_id ? `Sent this computer's clipboard to ${targets[0]!.name}` : "Sent this computer's clipboard to every connected device");
  }

  async get_clipboard_settings(): Promise<ClipboardSettings> {
    return clone(this.clipboardSettings);
  }

  async update_clipboard_settings(patch: Partial<ClipboardSettings>): Promise<ClipboardSettings> {
    if (patch.max_image_bytes !== undefined && (!Number.isFinite(patch.max_image_bytes) || patch.max_image_bytes < 0)) {
      throw new HubError("The image size limit must be a positive number of bytes.", "invalid_argument");
    }
    this.clipboardSettings = { ...this.clipboardSettings, ...patch };
    this.ctx.log("info", "Clipboard settings changed");
    return clone(this.clipboardSettings);
  }

  async get_last_clipboard(): Promise<ClipboardContent | null> {
    return clone(this.lastClipboard);
  }

  /** Content arrives from a device (mock control). */
  simulateClipboard(from: DeviceId, kind: "text" | "image" = "text"): void {
    if (!this.enabledFor(from, "clipboard")) {
      this.ctx.log("debug", "Clipboard content not accepted: clipboard sync is off for that device");
      return;
    }
    const now = Date.now();
    const texts = ["https://maps.app.goo.gl/q7Lm2", "Flat 4, 21 Elm Road, Leeds LS6 2AB", "Booking ref 4XK9Q", "Wi-Fi password is on the fridge"];
    const content: ClipboardContent =
      kind === "image"
        ? { kind: "image", mime: "image/png", text: null, data_path: "/mock/clipboard/screenshot.png", size: 412_000, origin: from, time: now }
        : (() => {
            const text = texts[hashOf(String(now)) % texts.length]!;
            return { kind: "text" as const, mime: "text/plain", text, data_path: null, size: text.length, origin: from, time: now };
          })();
    if (kind === "image" && content.size > this.clipboardSettings.max_image_bytes) {
      this.ctx.log("info", "Skipped an image from the clipboard: larger than the size limit");
      return;
    }
    this.lastClipboard = content;
    this.ctx.emit("clipboard_received", { from, content: clone(content), apply: this.clipboardSettings.auto_apply });
    this.ctx.log("debug", `Clipboard content from ${this.ctx.device(from)?.name ?? "a device"}${this.clipboardSettings.auto_apply ? ", applied" : ", not applied (automatic apply is off)"}`);
  }

  private clipboardTick(): void {
    const phone = fakeDeviceId("phone");
    const laptop = fakeDeviceId("laptop");
    const from = [phone, laptop].find((id) => this.ctx.device(id)?.state === "online");
    if (from) this.simulateClipboard(from, "text");
    this.ctx.after(PHASE2_TIMING.clipboardEveryMs, () => this.clipboardTick());
  }

  // ------------------------------------------------------------ notifications

  async list_notifications(
    source: DeviceId,
    state: NotificationListState,
    before_seq: number | null,
    limit: number,
    query: string | null,
    app_id: string | null,
  ): Promise<NotificationItem[]> {
    const cutoff = Date.now() - this.notificationSettings.history_days * DAY;
    const q = query?.trim().toLowerCase() ?? "";
    const items = (this.notifications.get(source) ?? [])
      .filter((i) => (state === "active" ? i.state === "active" : true))
      .filter((i) => i.state === "active" || i.time >= cutoff)
      .filter((i) => before_seq === null || i.seq < before_seq)
      .filter((i) => !app_id || i.app_id === app_id)
      .filter((i) => !q || [i.title, i.text, i.app_name].some((s) => s.toLowerCase().includes(q)))
      .sort((a, b) => b.seq - a.seq);
    return clone(items.slice(0, Math.max(0, limit)));
  }

  private findItem(source: DeviceId, key: string): NotificationItem {
    const item = this.notifications.get(source)?.find((i) => i.key === key);
    if (!item || item.state !== "active") throw new HubError("This notification is no longer there.", "not_found");
    return item;
  }

  async notification_action(source: DeviceId, key: string, action_id: string, text: string | null): Promise<void> {
    const device = this.requirePaired(source);
    const item = this.findItem(source, key);
    const action = item.actions.find((a) => a.id === action_id);
    if (!action) throw new HubError("That action is not offered any more.", "invalid_argument");
    if (action.input && !text?.trim()) throw new HubError("Type a reply first.", "invalid_argument");
    if (device.state !== "online") throw new HubError(`${device.name} is offline. Replies and actions need it to be reachable.`, "unreachable");
    await this.wait(PHASE2_TIMING.actionMs);
    if (this.ctx.device(source)?.state !== "online") throw new HubError(`Lost the connection to ${device.name}.`, "unreachable");
    this.ctx.log("info", action.input ? `Replied to ${item.title} through ${device.name}` : `${action.label} on ${device.name}: ${item.title}`);
    // The app on the phone clears the notification once it is answered.
    this.dismissItem(source, key);
  }

  async notification_dismiss(source: DeviceId, key: string): Promise<void> {
    const device = this.requirePaired(source);
    this.findItem(source, key);
    if (device.state !== "online") {
      const pending = this.pendingDismissals.get(source) ?? [];
      pending.push(key);
      this.pendingDismissals.set(source, pending);
      this.ctx.log("info", `Dismissed here; ${device.name} is told when it reconnects`);
    }
    this.dismissItem(source, key);
  }

  async list_notification_history_apps(source: DeviceId): Promise<HistoryApp[]> {
    const counts = new Map<string, HistoryApp>();
    for (const i of this.notifications.get(source) ?? []) {
      const have = counts.get(i.app_id);
      if (have) have.count += 1;
      else counts.set(i.app_id, { app_id: i.app_id, app_name: i.app_name, count: 1 });
    }
    return [...counts.values()].sort((a, b) => a.app_name.localeCompare(b.app_name));
  }

  async get_notification_icon(): Promise<string | null> {
    return null;
  }

  /** The mock's icons are small generated SVGs, so the page shows an icon where the real app shows a fetched PNG. */
  async notification_icon_url(hash: string): Promise<string | null> {
    const app = MOCK_ICON_APPS[hash.replace(/^mock-icon:/, "")];
    if (!app) return null;
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><rect width="48" height="48" rx="11" fill="${app.color}"/><text x="24" y="31" font-family="Segoe UI, Arial, sans-serif" font-size="${app.letter.length > 1 ? 20 : 25}" font-weight="700" text-anchor="middle" fill="#fff">${app.letter}</text></svg>`;
    return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
  }

  async clear_notification_history(source: DeviceId | null): Promise<void> {
    const sources = source ? [source] : [...this.notifications.keys()];
    for (const s of sources) {
      this.notifications.set(s, (this.notifications.get(s) ?? []).filter((i) => i.state === "active"));
      this.ctx.emit("notification_history_changed", { source: s });
    }
    this.ctx.log("info", source ? `Cleared the notification history of ${this.ctx.device(source)?.name ?? "a device"} on this computer` : "Cleared all notification history on this computer");
  }

  async get_notification_settings(): Promise<NotificationSettings> {
    return clone(this.notificationSettings);
  }

  async update_notification_settings(patch: Partial<NotificationSettings>): Promise<NotificationSettings> {
    if (patch.history_days !== undefined && (!Number.isInteger(patch.history_days) || patch.history_days < 1)) {
      throw new HubError("Keep history for at least one day.", "invalid_argument");
    }
    const shorter = patch.history_days !== undefined && patch.history_days < this.notificationSettings.history_days;
    this.notificationSettings = { ...this.notificationSettings, ...patch };
    if (patch.silent_devices) this.ctx.log("info", "Notification pop-ups changed for some devices");
    if (shorter) {
      const cutoff = Date.now() - this.notificationSettings.history_days * DAY;
      for (const [source, items] of this.notifications) {
        this.notifications.set(source, items.filter((i) => i.state === "active" || i.time >= cutoff));
        this.ctx.emit("notification_history_changed", { source });
      }
    }
    this.ctx.log("info", "Notification settings changed");
    return clone(this.notificationSettings);
  }

  private dismissItem(source: DeviceId, key: string): void {
    const items = this.notifications.get(source) ?? [];
    const item = items.find((i) => i.key === key);
    if (!item || item.state === "dismissed") return;
    const updated: NotificationItem = { ...item, state: "dismissed", dismissed_at: Date.now(), seq: this.nextSeq(source) };
    const keep = this.modeOf(source, item.app_id) === "sync";
    // An app set to "no history" is not stored anywhere once dismissed.
    this.notifications.set(source, keep ? items.map((i) => (i.key === key ? updated : i)) : items.filter((i) => i.key !== key));
    this.ctx.emit("notification_changed", { item: clone(updated), is_new: false, backfill: false, stored: keep, present: false });
  }

  /** A notification is posted on a device (mock control). Apps set to "off" never leave it. */
  simulateNotification(source: DeviceId, template: NotificationTemplate, options: { backfill?: boolean; time?: number } = {}): NotificationItem | null {
    const device = this.ctx.device(source);
    const appName = this.appName(source, template.app_id);
    if (this.modeOf(source, template.app_id) === "off") {
      this.ctx.log("debug", `${appName} is set to Off on ${device?.name ?? "the device"}: nothing left it`);
      return null;
    }
    if (!this.enabledFor(source, "notifications")) {
      this.ctx.log("debug", `Notification from ${device?.name ?? "a device"} not accepted: notifications are off for it`);
      return null;
    }
    if (device?.state !== "online") return null;
    const item = this.itemFrom(source, template, options.time ?? Date.now());
    item.seq = this.nextSeq(source);
    this.notifications.set(source, [...(this.notifications.get(source) ?? []), item]);
    const backfill = options.backfill ?? false;
    const { show_from_others, silent_devices } = this.notificationSettings;
    this.ctx.emit("notification_changed", { item: clone(item), is_new: true, backfill, stored: true, present: !backfill && show_from_others && !silent_devices.includes(source) });
    return clone(item);
  }

  simulateNotificationKind(source: DeviceId, kind: "message" | "call" | "delivery" | "calendar" | "no_history" | "off"): void {
    const pick = (app: string) => PHONE_STREAM.find((t) => t.app_id.includes(app))!;
    const template =
      kind === "message"
        ? pick("whatsapp")
        : kind === "call"
          ? pick("dialer")
          : kind === "delivery"
            ? pick("dhl")
            : kind === "calendar"
              ? pick("calendar")
              : kind === "no_history"
                ? PHONE_NO_HISTORY_APP
                : PHONE_OFF_APP;
    const item = this.simulateNotification(source, template);
    if (item && kind === "call") this.scheduleMissedCall(source, item);
  }

  /** The phone's owner dismissed something on the phone (mock control): it goes away here too. */
  simulateDismissOnSource(source: DeviceId): void {
    const active = (this.notifications.get(source) ?? []).filter((i) => i.state === "active").sort((a, b) => a.time - b.time);
    const oldest = active[0];
    if (oldest) this.dismissItem(source, oldest.key);
  }

  private scheduleMissedCall(source: DeviceId, call: NotificationItem): void {
    this.ctx.after(PHASE2_TIMING.callRingsMs, () => {
      const still = this.notifications.get(source)?.find((i) => i.key === call.key && i.state === "active");
      if (!still) return;
      this.dismissItem(source, call.key);
      this.simulateNotification(source, {
        app_id: call.app_id,
        title: "Missed call",
        text: call.text,
        actions: [
          { id: "call_back", label: "Call back", input: false },
          { id: "message", label: "Message", input: false },
        ],
      });
    });
  }

  private scheduleNotification(): void {
    const [lo, hi] = PHASE2_TIMING.notificationEveryMs;
    this.ctx.after(lo + this.ctx.random() * (hi - lo), () => {
      const phone = fakeDeviceId("phone");
      const template = PHONE_STREAM[this.streamIndex % PHONE_STREAM.length]!;
      this.streamIndex += 1;
      const item = this.simulateNotification(phone, template);
      if (item && template.title === "Incoming call") this.scheduleMissedCall(phone, item);
      // Keep the phone's list from growing without end: its owner reads some there.
      const active = (this.notifications.get(phone) ?? []).filter((i) => i.state === "active");
      if (active.length > 6) this.simulateDismissOnSource(phone);
      this.scheduleNotification();
    });
  }

  // ------------------------------------------------------------ connection changes (called by MockHub)

  /** A device came back: deliver dismissals made while it was away, and receive what was missed. */
  onDeviceOnline(id: DeviceId, lastSeen: number | null): void {
    const pending = this.pendingDismissals.get(id);
    if (pending?.length) {
      this.ctx.log("info", `Delivered ${pending.length} dismissal${pending.length === 1 ? "" : "s"} made while ${this.ctx.device(id)?.name ?? "it"} was offline`);
      this.pendingDismissals.delete(id);
    }
    const backfill = id === fakeDeviceId("tablet") ? TABLET_BACKFILL : id === fakeDeviceId("phone") ? PHONE_BACKFILL : [];
    if (backfill.length === 0 || !this.enabledFor(id, "notifications")) return;
    const from = lastSeen ?? Date.now() - HOUR;
    const span = Math.max(MINUTE, Date.now() - from);
    backfill.forEach((t, i) => this.simulateNotification(id, t, { backfill: true, time: from + Math.floor(((i + 1) / (backfill.length + 1)) * span) }));
    this.ctx.emit("notification_history_changed", { source: id });
    this.ctx.log("info", `Received ${backfill.length} notifications ${this.ctx.device(id)?.name ?? "it"} posted while apart`);
  }

  /** A device dropped: its running transfers fail, and it is no longer ringing as far as this side knows. */
  onDeviceOffline(id: DeviceId): void {
    const name = this.ctx.device(id)?.name ?? "the device";
    for (const record of this.transfers.values()) {
      if (record.transfer.peer === id && !isFinishedTransfer(record.transfer.state)) this.finishTransfer(record, "failed", `lost the connection to ${name}`);
    }
    if (this.ringing.delete(id)) this.ctx.emit("ring_state_changed", { device_id: id, ringing: false });
  }

  // ------------------------------------------------------------ files and links

  async send_files(device_id: DeviceId, paths: string[]): Promise<Transfer> {
    if (paths.length === 0) throw new HubError("Choose at least one file.", "invalid_argument");
    const device = this.requireOnline(device_id, "Files are sent while it is online.");
    this.requireCapability(device, "files", "file transfer");
    const items = paths.flatMap(itemsFor);
    const record = this.createTransfer(device_id, "outgoing", items);
    const failName = paths.find((p) => /fail/i.test(baseName(p)));
    record.failAt = failName ? 0.45 : null;
    this.ctx.log("info", `Offering ${items.length === 1 ? items[0]!.name : `${items.length} files`} to ${device.name}`);
    const decline = this.declineNext;
    this.declineNext = false;
    this.ctx.after(PHASE2_TIMING.acceptMs, () => {
      if (record.transfer.state !== "offered") return;
      if (decline) {
        this.finishTransfer(record, "declined", null);
        this.ctx.log("info", `${device.name} declined the files`);
      } else {
        this.startProgress(record);
      }
    });
    return clone(record.transfer);
  }

  async accept_transfer(id: string): Promise<void> {
    const record = this.transfers.get(id);
    if (!record || record.transfer.state !== "offered" || record.transfer.direction !== "incoming") throw new HubError("This transfer is not waiting for an answer.", "not_found");
    this.startProgress(record);
  }

  async decline_transfer(id: string): Promise<void> {
    const record = this.transfers.get(id);
    if (!record || record.transfer.state !== "offered" || record.transfer.direction !== "incoming") throw new HubError("This transfer is not waiting for an answer.", "not_found");
    this.finishTransfer(record, "declined", null);
  }

  async cancel_transfer(id: string): Promise<void> {
    const record = this.transfers.get(id);
    if (!record || isFinishedTransfer(record.transfer.state)) throw new HubError("This transfer has already ended.", "not_found");
    this.finishTransfer(record, "cancelled", null);
    this.ctx.log("info", "Cancelled a transfer");
  }

  async list_transfers(): Promise<Transfer[]> {
    return [...this.transfers.values()].map((r) => clone(r.transfer)).sort((a, b) => b.started_at - a.started_at);
  }

  async clear_finished_transfers(): Promise<number> {
    const ids: string[] = [];
    for (const [id, record] of this.transfers) {
      if (!isFinishedTransfer(record.transfer.state)) continue;
      this.transfers.delete(id);
      ids.push(id);
    }
    // Like the core: one event with the removed ids, none when nothing was removed.
    if (ids.length > 0) this.ctx.emit("transfers_cleared", { ids });
    return ids.length;
  }

  async get_file_settings(): Promise<FileSettings> {
    return clone(this.fileSettings);
  }

  async update_file_settings(patch: Partial<FileSettings>): Promise<FileSettings> {
    if (patch.receive_dir !== undefined && !patch.receive_dir.trim()) throw new HubError("Choose a folder for received files.", "invalid_argument");
    this.fileSettings = { ...this.fileSettings, ...patch };
    this.ctx.log("info", "File settings changed");
    return clone(this.fileSettings);
  }

  async send_link(device_id: DeviceId, text: string): Promise<void> {
    const trimmed = text.trim();
    if (!trimmed) throw new HubError("Type or paste a link first.", "invalid_argument");
    if (trimmed.length > 4096) throw new HubError("That is too long to send as a link.", "invalid_argument");
    const device = this.requireOnline(device_id, "Links are sent while it is online.");
    this.requireCapability(device, "link", "links");
    await this.wait(200);
    this.ctx.log("info", `Sent a link to ${device.name}`);
  }

  /** Files arrive from a device (mock control). `ask` makes it wait for an answer, as with automatic accept off. */
  simulateIncomingTransfer(from: DeviceId, options: { names?: string[]; ask?: boolean } = {}): Transfer | null {
    const device = this.ctx.device(from);
    if (device?.state !== "online" || !this.enabledFor(from, "files")) return null;
    const names = options.names ?? ["Boarding pass.pdf", "PXL_20261113_090112.jpg", "PXL_20261113_090118.jpg"];
    const record = this.createTransfer(from, "incoming", names.flatMap(itemsFor));
    this.ctx.log("info", `${device.name} is sending ${record.transfer.items.length === 1 ? record.transfer.items[0]!.name : `${record.transfer.items.length} files`}`);
    if (!options.ask && this.fileSettings.auto_accept) this.startProgress(record);
    return clone(record.transfer);
  }

  /** The next file sent is declined by the other side (mock control). */
  setDeclineNext(decline: boolean): void {
    this.declineNext = decline;
  }

  getDeclineNext(): boolean {
    return this.declineNext;
  }

  simulateIncomingLink(from: DeviceId, text = "https://en.wikipedia.org/wiki/Peer-to-peer"): void {
    if (this.ctx.device(from)?.state !== "online" || !this.enabledFor(from, "link")) return;
    this.ctx.emit("link_received", { from, text });
    this.ctx.log("info", `${this.ctx.device(from)?.name ?? "A device"} sent a link`);
  }

  private createTransfer(peer: DeviceId, direction: Transfer["direction"], items: TransferItem[]): TransferRecord {
    this.transferCounter += 1;
    const transfer: Transfer = {
      id: `mock-transfer-${this.transferCounter}`,
      peer,
      direction,
      items,
      bytes_total: items.reduce((s, i) => s + i.size, 0),
      bytes_done: 0,
      state: "offered",
      error: null,
      saved_paths: [],
      started_at: Date.now(),
      origin: "send",
    };
    const record: TransferRecord = { transfer, timer: null, failAt: null };
    this.transfers.set(transfer.id, record);
    this.ctx.emit("transfer_changed", clone(transfer));
    return record;
  }

  private startProgress(record: TransferRecord): void {
    const t = record.transfer;
    t.state = "transferring";
    this.ctx.emit("transfer_changed", clone(t));
    const device = this.ctx.device(t.peer);
    const rate = device?.path === "relay" ? PHASE2_TIMING.relayRate : PHASE2_TIMING.directRate;
    const step = (rate * PHASE2_TIMING.progressMs) / 1000;
    record.timer = setInterval(() => {
      if (isFinishedTransfer(t.state)) return;
      t.bytes_done = Math.min(t.bytes_total, t.bytes_done + step * (0.8 + this.ctx.random() * 0.4));
      t.bytes_done = Math.round(t.bytes_done);
      if (t.direction === "incoming") {
        // Items are saved as each one completes.
        let sum = 0;
        t.items.forEach((item, i) => {
          sum += item.size;
          if (t.bytes_done >= sum && t.saved_paths.length === i) t.saved_paths.push(this.savePath(item.name));
        });
      }
      if (record.failAt !== null && t.bytes_done >= t.bytes_total * record.failAt) {
        this.finishTransfer(record, "failed", `the connection to ${device?.name ?? "the device"} was lost`);
        return;
      }
      if (t.bytes_done >= t.bytes_total) {
        this.finishTransfer(record, "done", null);
        this.ctx.log("info", t.direction === "incoming" ? `Received ${t.items.length === 1 ? t.items[0]!.name : `${t.items.length} files`}` : `Sent to ${device?.name ?? "the device"}`);
        return;
      }
      this.ctx.emit("transfer_changed", clone(t));
    }, PHASE2_TIMING.progressMs);
  }

  private finishTransfer(record: TransferRecord, state: Transfer["state"], error: string | null): void {
    if (record.timer) clearInterval(record.timer);
    record.timer = null;
    record.transfer.state = state;
    record.transfer.error = error;
    if (state === "done") record.transfer.bytes_done = record.transfer.bytes_total;
    if (state === "failed" && error) this.ctx.log("warn", `Transfer failed: ${error}`);
    this.ctx.emit("transfer_changed", clone(record.transfer));
  }

  // ------------------------------------------------------------ ring

  async ring(device_id: DeviceId): Promise<void> {
    const device = this.requireOnline(device_id, "It can be rung while it is online.");
    this.requireCapability(device, "ring", "ring");
    this.ringing.add(device_id);
    this.ctx.emit("ring_state_changed", { device_id, ringing: true });
    this.ctx.log("info", `${device.name} is ringing`);
    // Its owner silences it there after a while (the device then reports it, and the state follows).
    if (this.ctx.simulate) this.ctx.after(PHASE2_TIMING.ringSilencedMs, () => this.simulateRingEndedOnDevice(device_id));
  }

  async stop_ring(device_id: DeviceId): Promise<void> {
    const device = this.requirePaired(device_id);
    if (this.ringing.delete(device_id)) {
      this.ctx.emit("ring_state_changed", { device_id, ringing: false });
      this.ctx.log("info", `Stopped ringing ${device.name}`);
    }
  }

  /** The device that was asked to ring was silenced there (mock control). */
  simulateRingEndedOnDevice(device_id: DeviceId): void {
    if (!this.ringing.delete(device_id)) return;
    this.ctx.emit("ring_state_changed", { device_id, ringing: false });
    this.ctx.log("info", `${this.ctx.device(device_id)?.name ?? "The device"} stopped ringing`);
  }

  isRinging(device_id: DeviceId): boolean {
    return this.ringing.has(device_id);
  }

  /** Another device asks this one to ring (mock control). Nothing is played: the mock has no sound. */
  simulateRingRequest(from: DeviceId): void {
    this.ctx.emit("ring_requested", { from });
    this.ctx.log("info", `${this.ctx.device(from)?.name ?? "A device"} is ringing this computer`);
  }

  simulateRingStopped(from: DeviceId): void {
    this.ctx.emit("ring_stopped", { from });
  }
}
