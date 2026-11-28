/**
 * MOCK BACKEND, phase 3 (docs/10-phase3-contract.md): messages, calls, media, storage, the screen without
 * debugging, network health, activity and the per-device clipboard, simulated in memory.
 *
 * The data is the design's invented cast (spec/phase3.md: Maya Okafor, Daniel Reyes, Mum, the short code 72000,
 * numbers in the 555-01xx range). The phone has two SIMs, eight conversations, a call log, two media sessions
 * and a storage tree with a camera roll; the tablet plays nothing and does not share its files; the asleep
 * laptop serves a shared folder. Pictures (media art, file thumbnails) are drawn on a canvas in the browser.
 *
 * Review knobs live on `knobs` (src/app/review.ts sets them from the URL): sending fails, the import runs,
 * the screen request is declined, not answered or busy, the phone keeps its files to itself.
 */
import {
  HubError,
  type ActivityEntry,
  type CallAction,
  type CallInfo,
  type CallRecord,
  type ClipboardRecord,
  type DeviceId,
  type HubEventName,
  type HubEvents,
  type LogLevel,
  type MediaAction,
  type MediaSession,
  type MediaState,
  type NetworkHealth,
  type NotificationApp,
  type NotificationAppMode,
  type PairedDevice,
  type ScreenSession,
  type ScreenSessionStart,
  type SimInfo,
  type SmsMessage,
  type SmsSendRequest,
  type SmsSettings,
  type SmsThread,
  type StorageEntry,
  type StorageListing,
  type StorageRoot,
  type StorageSettings,
  type StorageSort,
  type Transfer,
} from "../contract";
import { fakeDeviceId } from "./ids";

export interface MockPhase3Context {
  selfId: () => DeviceId;
  simulate: boolean;
  emit<E extends HubEventName>(event: E, payload: HubEvents[E]): void;
  log(level: LogLevel, message: string): void;
  after(ms: number, fn: () => void): ReturnType<typeof setTimeout>;
  device(id: DeviceId): PairedDevice | undefined;
  /** Hands a transfer to phase 2's list (copies from a device's files are ordinary transfers). */
  trackTransfer(t: Transfer): void;
}

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const MB = 1_000_000;

export interface MockPhase3Knobs {
  /** The next sends fail with this reason. */
  sendFails: string | null;
  /** The phone is still copying older messages (the first import). */
  importing: boolean;
  /** How the next screen request is answered. */
  screenAnswer: "accept" | "decline" | "ignore" | "busy";
  /** The phone shares its screen view only (no tap and type). */
  viewOnly: boolean;
  /** The phone lets this PC browse only its media collections. */
  limitedFiles: boolean;
  /** The phone keeps its app choices to itself (allow_remote_app_modes off). */
  appModesRefused: boolean;
  /** The phone runs an older AxiHub (the remote app list is refused as unknown). */
  appModesOld: boolean;
  /** The phone takes its time answering for its apps (the Asking note stays). */
  appModesSlow: boolean;
  /** The PC's discovery or relay is unhealthy. */
  network: "ok" | "away-bad" | "local-bad";
}

interface Person {
  name: string | null;
  number: string;
}

const PEOPLE: Record<string, Person> = {
  maya: { name: "Maya Okafor", number: "+1 555 0142" },
  mum: { name: "Mum", number: "+1 555 0123" },
  daniel: { name: "Daniel Reyes", number: "+1 555 0187" },
  bank: { name: null, number: "72000" },
  dental: { name: "Bright Smile Dental", number: "+1 555 0110" },
  sam: { name: "Sam Carter", number: "+1 555 0168" },
  parcel: { name: null, number: "+1 555 0199" },
  priya: { name: "Priya Shah", number: "+1 555 0155" },
};

/** Today at hh:mm, or n days ago at hh:mm. */
function at(hhmm: string, daysAgo = 0): number {
  const [h, m] = hhmm.split(":").map(Number);
  const d = new Date();
  d.setHours(h ?? 0, m ?? 0, 0, 0);
  // Keep today's times in the past even early in the morning, so "Today" lists read naturally.
  let t = d.getTime() - daysAgo * DAY;
  if (daysAgo === 0 && t > Date.now()) t = Date.now() - (24 * HOUR - (t - Date.now())) % (6 * HOUR);
  return t;
}

type Msg = [id: string, dir: "in" | "out", body: string, time: number, extra?: Partial<SmsMessage>];

function threadsFixture(): Record<string, { who: string; sim: number; msgs: Msg[] }> {
  return {
    "t-maya": {
      who: "maya",
      sim: 0,
      msgs: [
        ["m1", "in", "Dinner’s at mine on Friday, 7:30. Bring nothing but yourself.", at("20:58")],
        ["m2", "out", "Perfect. Can I bring the salad anyway?", at("21:02")],
        ["m3", "in", "If you insist. The lemon one, please.", at("21:05")],
        ["m4", "out", "Lemon one it is. Should I pick up Sam on the way?", at("21:38"), { status: "failed" }],
        ["m5", "in", "Sam’s getting a ride with Daniel.", at("21:40"), { read: false }],
        ["m6", "in", "Are you still bringing the salad? We’re 8 now, not 7.", at("21:44"), { read: false }],
      ],
    },
    "t-mum": {
      who: "mum",
      sim: 0,
      msgs: [
        ["u1", "out", "How was the park?", at("18:40")],
        ["u2", "in", "Look who learned to walk today!", at("19:20"), { kind: "mms", attachments: 2 }],
        ["u3", "out", "That’s wonderful. Call you tomorrow!", at("19:31")],
      ],
    },
    "t-daniel": {
      who: "daniel",
      sim: 1,
      msgs: [
        ["d1", "in", "Keys are under the blue pot. Back Sunday.", at("18:12")],
        ["d2", "out", "Got it, thanks. Safe trip!", at("18:15")],
      ],
    },
    "t-bank": { who: "bank", sim: 0, msgs: [["b1", "in", "Your verification code is 482913. It expires in 10 minutes. Don’t share it with anyone.", at("17:03")]] },
    "t-dental": {
      who: "dental",
      sim: 0,
      msgs: [
        ["x1", "in", "Reminder: cleaning with Dr. Lee on Mon 17 Nov at 9:30. Reply C to confirm.", at("10:14", 1)],
        ["x2", "out", "C", at("10:20", 1)],
      ],
    },
    "t-sam": {
      who: "sam",
      sim: 0,
      msgs: [
        ["s1", "in", "Table’s booked for 8 at the Thai place on Elm Street.", at("19:48", 2)],
        ["s2", "out", "Great, see you there.", at("19:50", 2)],
      ],
    },
    "t-parcel": { who: "parcel", sim: 1, msgs: [["p1", "in", "Your parcel is waiting at the pickup point on 4th Avenue until Sat. Reply STOP to opt out.", at("09:30", 3)]] },
    "t-priya": { who: "priya", sim: 0, msgs: [["r1", "in", "Book club moved to Thursday, same time.", at("17:20", 4)]] },
  };
}

function callsFixture(): Array<[who: string | null, kind: CallRecord["kind"], time: number, dur: number, sim: number]> {
  return [
    ["daniel", "missed", at("20:12"), 0, 1],
    ["parcel", "declined", at("18:40"), 0, 0],
    ["dental", "incoming", at("16:40"), 151, 0],
    ["maya", "outgoing", at("13:05"), 768, 0],
    ["mum", "incoming", at("19:02", 1), 1450, 0],
    ["sam", "missed", at("08:55", 1), 0, 0],
    ["priya", "outgoing", at("17:30", 2), 242, 0],
    [null, "missed", at("22:10", 3), 0, 1],
  ];
}

interface Node {
  entry: StorageEntry;
  children?: Node[];
}

function file(path: string, mb: number, time: number, mime: string, extra: Partial<StorageEntry> = {}): Node {
  const name = path.split("/").pop() ?? path;
  return { entry: { name, path, dir: false, size: Math.round(mb * MB), modified: time, mime, thumbnail: mime.startsWith("image/"), duration_ms: null, ...extra } };
}

function dir(path: string, time: number, children: Node[] = []): Node {
  const name = path.split("/").pop() ?? path;
  return { entry: { name, path, dir: true, size: 0, modified: time, mime: null, thumbnail: false, duration_ms: null }, children };
}

function phoneTree(): Node[] {
  const cam = (n: string, mb: number, t: number, video?: number) =>
    file(`DCIM/Camera/${n}`, mb, t, video ? "video/mp4" : "image/jpeg", video ? { thumbnail: true, duration_ms: video } : {});
  const camera = [
    cam("PXL_20261114_211802.jpg", 3.4, at("21:18")),
    cam("PXL_20261114_184512.jpg", 2.3, at("18:45")),
    cam("PXL_20261114_184455.mp4", 48.6, at("18:44"), 42_000),
    cam("PXL_20261114_133020.jpg", 2.9, at("13:30")),
    cam("PXL_20261113_190411.jpg", 3.1, at("19:04", 1)),
    cam("PXL_20261113_190402.jpg", 3.0, at("19:04", 1)),
    cam("PXL_20261113_090115.jpg", 2.2, at("09:01", 1)),
    cam("PXL_20261112_201930.mp4", 112.4, at("20:19", 2), 118_000),
    cam("PXL_20261112_174808.jpg", 2.7, at("17:48", 2)),
    cam("PXL_20261111_080032.jpg", 1.9, at("08:00", 3)),
    cam("PXL_20261110_221545.jpg", 2.4, at("22:15", 4)),
    cam("PXL_20261110_181210.jpg", 2.6, at("18:12", 4)),
  ];
  return [
    dir("Alarms", at("10:00", 250)),
    dir("DCIM", at("21:18"), [dir("DCIM/Camera", at("21:18"), camera), dir("DCIM/Screenshots", at("22:05", 1), [file("DCIM/Screenshots/Screenshot_20261113_220512.png", 1.1, at("22:05", 1), "image/png")])]),
    dir("Documents", at("11:20", 4)),
    dir("Download", at("20:40"), [
      dir("Download/AxiHub", at("20:40")),
      file("Download/Boarding pass.pdf", 0.2, at("19:05"), "application/pdf"),
      file("Download/Lease renewal 2027.pdf", 1.4, at("16:22", 1), "application/pdf"),
      file("Download/Lemon salad recipe.pdf", 0.6, at("12:10", 2), "application/pdf"),
      file("Download/Concert tickets.pdf", 0.3, at("09:40", 3), "application/pdf"),
      file("Download/Screenshot_20261113_220512.png", 1.1, at("22:05", 1), "image/png"),
    ]),
    dir("Movies", at("10:00", 40)),
    dir("Music", at("10:00", 70), [file("Music/Harbour Lights.mp3", 8.2, at("10:00", 70), "audio/mpeg", { duration_ms: 225_000 })]),
    // A big folder: paging (200 a page) and thumbnails for the tiles on screen only.
    dir("Pictures", at("22:05", 1), [
      dir(
        "Pictures/Old phone",
        at("09:00", 400),
        Array.from({ length: 340 }, (_, i) => file(`Pictures/Old phone/IMG_${String(1000 + i)}.jpg`, 1.5 + (i % 7) / 3, at("09:00", 400 + i), "image/jpeg")),
      ),
    ]),
    dir("Podcasts", at("08:10")),
    // A slow folder: "Opening Recordings on Pixel phone…" shows after 300 ms.
    dir("Recordings", at("10:00", 100), [file("Recordings/Voice 001.m4a", 2.1, at("10:00", 100), "audio/mp4", { duration_ms: 95_000 })]),
  ];
}

/** The phone's USB drive and the laptop's shared folder. */
function smallTree(prefix: string): Node[] {
  return [dir(`${prefix}Backups`, at("12:00", 30)), file(`${prefix}Hegra at sunset.jpg`, 6.8, at("20:40"), "image/jpeg"), file(`${prefix}Receipt.pdf`, 0.4, at("21:33"), "application/pdf")];
}

/** A picture for the mock, drawn on a canvas (flat shapes; the browser only). */
function picture(seed: string, w: number, h: number): string | null {
  if (typeof document === "undefined") return null;
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const g = c.getContext("2d");
  if (!g) return null;
  let x = 0;
  for (const ch of seed) x = (x * 31 + ch.charCodeAt(0)) >>> 0;
  const pick = <T,>(a: T[]) => a[(x = (x * 1103515245 + 12345) >>> 0) % a.length]!;
  const skies = ["#E9B98A", "#9DB7C9", "#C6A6B8", "#B8C9A3", "#E0C48F", "#8FA8C0"];
  const lands = ["#B3643C", "#3F5B4C", "#6E4A3C", "#2F4858", "#8A6A3A", "#4A5A3A"];
  g.fillStyle = pick(skies);
  g.fillRect(0, 0, w, h);
  g.fillStyle = "rgba(255,255,255,.55)";
  g.beginPath();
  g.arc(w * (0.2 + (x % 60) / 100), h * 0.3, h * 0.12, 0, Math.PI * 2);
  g.fill();
  g.fillStyle = pick(lands);
  g.beginPath();
  g.moveTo(0, h * 0.62);
  g.quadraticCurveTo(w * 0.35, h * (0.45 + (x % 20) / 100), w * 0.65, h * 0.6);
  g.quadraticCurveTo(w * 0.85, h * 0.68, w, h * 0.55);
  g.lineTo(w, h);
  g.lineTo(0, h);
  g.fill();
  g.fillStyle = "rgba(0,0,0,.18)";
  g.fillRect(0, h * 0.82, w, h * 0.18);
  return c.toDataURL("image/jpeg", 0.85);
}

/** The mock album's running order, for a track that ends. */
const NEXT_TRACK: Record<string, string> = { "Slow Tide": "Harbour Lights", "Harbour Lights": "Paper Boats", "Paper Boats": "Slow Tide" };

export class MockPhase3 {
  readonly knobs: MockPhase3Knobs = { sendFails: null, importing: false, screenAnswer: "accept", viewOnly: false, limitedFiles: false, appModesRefused: false, appModesOld: false, appModesSlow: false, network: "ok" };
  private readonly phone = fakeDeviceId("phone");
  private readonly tablet = fakeDeviceId("tablet");
  private readonly laptop = fakeDeviceId("laptop");
  private seq = 1000;
  private readonly messages = new Map<string, SmsMessage[]>();
  private readonly sims: SimInfo[] = [
    { slot: 0, label: "Personal" },
    { slot: 1, label: "Work" },
  ];
  private smsSettings: SmsSettings = { show_from_others: true, keep_days: 0 };
  private history: CallRecord[] = [];
  private calls: CallInfo[] = [];
  private callTimers: ReturnType<typeof setTimeout>[] = [];
  private media = new Map<DeviceId, MediaState>();
  private storageSettings: StorageSettings;
  private trees = new Map<DeviceId, Node[]>();
  private activity: ActivityEntry[] = [];
  private activityId = 0;
  private lastCopied = new Map<DeviceId, ClipboardRecord>();
  private screen = new Map<DeviceId, ScreenSession>();
  private requests = 0;
  private appModes = new Map<string, NotificationAppMode>();

  constructor(private readonly ctx: MockPhase3Context) {
    const threads = threadsFixture();
    for (const [thread, t] of Object.entries(threads)) {
      const p = PEOPLE[t.who]!;
      this.messages.set(
        thread,
        t.msgs.map(([id, dir, body, time, extra]) => this.message(thread, p, dir, body, time, t.sim, { id, ...extra })),
      );
    }
    this.history = callsFixture().map(([who, kind, time, dur, sim], i) => ({
      source: this.phone,
      id: `c${i}`,
      seq: ++this.seq,
      number: who ? PEOPLE[who]!.number : null,
      contact_name: who ? PEOPLE[who]!.name : null,
      kind,
      time,
      duration_s: dur,
      sim,
    }));
    const now = Date.now();
    this.media.set(this.phone, {
      source: this.phone,
      sessions: [
        this.session("sp1", "com.spotify.music", "Spotify", "Slow Tide", "The Paper Lanterns", "Harbour Lights", 225_000, 72_000, "playing"),
        this.session("pc1", "au.com.shiftyjelly.pocketcasts", "Pocket Casts", "Episode 112: Making do", "Small Rooms", "", 2_910_000, 1_450_000, "paused"),
      ],
      volume: { level: 9, max: 15, muted: false },
      updated_at: now,
    });
    this.media.set(this.tablet, { source: this.tablet, sessions: [], volume: { level: 6, max: 15, muted: false }, updated_at: now });
    this.trees.set(this.phone, phoneTree());
    this.trees.set(this.laptop, smallTree(""));
    this.storageSettings = {
      shared_folders: [
        { id: "received", name: "Received files", path: "C:\\Users\\you\\Downloads\\AxiHub", writable: true },
        { id: "pictures", name: "Pictures", path: "C:\\Users\\you\\Pictures", writable: false },
      ],
    };
    const seedActivity: Array<[string, DeviceId | null, Record<string, string>, number]> = [
      ["sms_sent", this.phone, { name: "Maya Okafor", address: "+1 555 0142", sim: "0" }, now - 2 * MINUTE],
      ["sms_failed", this.phone, { name: "Maya Okafor", address: "+1 555 0142", sim: "0" }, now - 9 * MINUTE],
      ["call_missed", this.phone, { name: "Daniel Reyes", number: "+1 555 0187", contact_name: "Daniel Reyes", sim: "1" }, at("20:12")],
      ["call_answered", this.phone, { name: "Bright Smile Dental", number: "+1 555 0110", contact_name: "Bright Smile Dental", sim: "0", seconds: "151" }, at("16:42")],
      ["files_received", this.phone, { count: "3", bytes: "8600000", first_name: "PXL_20261114_211802.jpg" }, at("16:10")],
      ["screen_viewed", this.phone, { seconds: "360" }, at("15:30")],
      ["connected", this.phone, {}, at("08:02")],
    ];
    for (const [kind, device, detail, time] of seedActivity.reverse()) this.addActivity(kind, device, detail, time);
    this.lastCopied.set(this.phone, {
      device: this.phone,
      direction: "received",
      content: { kind: "text", mime: "text/plain", text: "https://maps.app.goo.gl/Padel-Club", data_path: null, size: 34, origin: this.phone, time: at("21:36") },
      time: at("21:36"),
    });
    if (ctx.simulate) this.ctx.after(1000, () => this.tickMedia());
  }

  dispose(): void {
    for (const t of this.callTimers) clearTimeout(t);
  }

  private message(thread: string, p: Person, dir: "in" | "out", body: string, time: number, sim: number, extra: Partial<SmsMessage> = {}): SmsMessage {
    return {
      source: this.phone,
      id: extra.id ?? `n${++this.seq}`,
      seq: ++this.seq,
      thread,
      address: p.number,
      contact_name: p.name,
      direction: dir === "in" ? "incoming" : "outgoing",
      body,
      attachments: 0,
      kind: "sms",
      time,
      read: true,
      status: dir === "in" ? "received" : "sent",
      sim,
      ...extra,
    };
  }

  private session(id: string, app_id: string, app_name: string, title: string, artist: string, album: string, dur: number, pos: number, state: MediaSession["state"]): MediaSession {
    return {
      id,
      app_id,
      app_name,
      title,
      artist,
      album,
      duration_ms: dur,
      position_ms: pos,
      position_at: Date.now(),
      rate: 1,
      state,
      art: `art-${id}`,
      actions: ["play", "pause", "toggle", "next", "previous", "seek"],
    };
  }

  private online(id: DeviceId): boolean {
    return this.ctx.device(id)?.state === "online";
  }

  private needOnline(id: DeviceId): void {
    if (!this.online(id)) throw new HubError(`${this.ctx.device(id)?.name ?? "That device"} is not connected.`, "unreachable");
  }

  private isPhone(source: DeviceId): boolean {
    return source === this.phone;
  }

  // ------------------------------------------------------------ the gaps

  async get_network_health(): Promise<NetworkHealth> {
    const n = this.knobs.network;
    return {
      relay: n === "away-bad" ? "unreachable" : "connected",
      relay_name: "euc1-1.relay.axihub.example",
      relay_latency_ms: n === "away-bad" ? null : 48,
      discovery: n === "local-bad" ? "stopped" : "running",
      local_addresses: ["192.168.1.24", "fd00::1c2b"],
      updated_at: Date.now(),
    };
  }

  async get_last_clipboard_for(device_id: DeviceId): Promise<ClipboardRecord | null> {
    return structuredClone(this.lastCopied.get(device_id) ?? null);
  }

  /** The phone's apps, as list_remote_notification_apps returns them. */
  async list_remote_notification_apps(source: DeviceId, base: NotificationApp[]): Promise<NotificationApp[]> {
    this.needOnline(source);
    if (this.knobs.appModesOld) throw new HubError("that device runs an older AxiHub version that cannot do this", "failed");
    await new Promise((r) => setTimeout(r, this.knobs.appModesSlow ? 600_000 : 350));
    return base.map((a) => ({ ...a, mode: this.appModes.get(`${source}|${a.app_id}`) ?? a.mode }));
  }

  async set_remote_notification_app_mode(source: DeviceId, app_id: string, mode: NotificationAppMode): Promise<void> {
    this.needOnline(source);
    if (this.knobs.appModesRefused) throw new HubError("this device does not allow other devices to change its apps’ modes", "failed");
    this.appModes.set(`${source}|${app_id}`, mode);
    this.ctx.after(250, () => this.ctx.emit("remote_notification_apps_changed", { source }));
  }

  private addActivity(kind: string, device: DeviceId | null, detail: Record<string, string>, time = Date.now()): ActivityEntry {
    const e: ActivityEntry = { id: ++this.activityId, time, device, kind, detail };
    this.activity.unshift(e);
    return e;
  }

  private record(kind: string, device: DeviceId | null, detail: Record<string, string>): void {
    const e = this.addActivity(kind, device, detail);
    this.ctx.emit("activity_added", structuredClone(e));
  }

  async list_activity(device_id: DeviceId | null, before_id: number | null, limit: number): Promise<ActivityEntry[]> {
    const n = limit === 0 ? 100 : Math.min(limit, 500);
    return structuredClone(this.activity.filter((e) => (!device_id || e.device === device_id) && (before_id === null || e.id < before_id)).slice(0, n));
  }

  async add_activity(kind: string, device_id: DeviceId | null, detail: Record<string, string>): Promise<ActivityEntry> {
    const e = this.addActivity(kind, device_id, detail);
    this.ctx.emit("activity_added", structuredClone(e));
    return structuredClone(e);
  }

  async clear_activity(device_id: DeviceId | null): Promise<number> {
    const before = this.activity.length;
    this.activity = this.activity.filter((e) => device_id !== null && e.device !== device_id);
    return before - this.activity.length;
  }

  // ------------------------------------------------------------ SMS

  private threadOf(thread: string, query: string | null): SmsThread | null {
    const msgs = [...(this.messages.get(thread) ?? [])].sort((a, b) => b.time - a.time || (a.id < b.id ? 1 : -1));
    const last = msgs[0];
    if (!last) return null;
    let match: SmsMessage | null = null;
    if (query) {
      const q = query.toLowerCase();
      const meta = `${last.contact_name ?? ""} ${last.address}`.toLowerCase();
      match = msgs.find((m) => m.body.toLowerCase().includes(q)) ?? null;
      if (!match && !meta.includes(q)) return null;
    }
    return {
      source: this.phone,
      thread,
      addresses: [last.address],
      contact_name: last.contact_name,
      last: structuredClone(last),
      unread: msgs.filter((m) => m.direction === "incoming" && !m.read).length,
      count: msgs.length,
      match: match ? structuredClone(match) : null,
    };
  }

  async list_sms_threads(source: DeviceId, before_time: number | null, before_thread: string | null, limit: number, query: string | null): Promise<SmsThread[]> {
    if (!this.isPhone(source)) return [];
    const n = limit === 0 ? 50 : Math.min(limit, 500);
    let list = [...this.messages.keys()].map((t) => this.threadOf(t, query?.trim() || null)).filter((t): t is SmsThread => !!t);
    if (this.knobs.importing) list = list.slice(0, 4);
    list.sort((a, b) => b.last.time - a.last.time || (a.thread < b.thread ? 1 : -1));
    if (before_time !== null) list = list.filter((t) => t.last.time < before_time || (t.last.time === before_time && before_thread !== null && t.thread < before_thread));
    return list.slice(0, n);
  }

  async list_sms(source: DeviceId, thread: string, before_time: number | null, before_id: string | null, limit: number): Promise<SmsMessage[]> {
    if (!this.isPhone(source)) return [];
    const n = limit === 0 ? 50 : Math.min(limit, 500);
    let list = [...(this.messages.get(thread) ?? [])].sort((a, b) => b.time - a.time || (a.id < b.id ? 1 : -1));
    if (before_time !== null) list = list.filter((m) => m.time < before_time || (m.time === before_time && before_id !== null && m.id < before_id));
    return structuredClone(list.slice(0, n));
  }

  async send_sms(source: DeviceId, address: string, body: string, sim: number | null): Promise<SmsSendRequest> {
    this.needOnline(source);
    const req: SmsSendRequest = { request_id: `r${++this.requests}`, source, address, body, sim, state: "queued", error: null, message_id: null, time: Date.now() };
    const thread = [...this.messages.entries()].find(([, m]) => m[0]?.address.replace(/\s/g, "") === address.replace(/\s/g, ""))?.[0] ?? `t-new-${this.requests}`;
    const person: Person = Object.values(PEOPLE).find((p) => p.number.replace(/\s/g, "") === address.replace(/\s/g, "")) ?? { name: null, number: address };
    const fails = this.knobs.sendFails ?? (/\bfail\b/i.test(body) ? "no service" : null);
    this.ctx.after(500, () => this.ctx.emit("sms_send_changed", { ...req, state: "sending" }));
    this.ctx.after(1900, () => {
      if (fails) {
        this.ctx.emit("sms_send_changed", { ...req, state: "failed", error: fails });
        this.record("sms_failed", source, { name: person.name ?? address, address, sim: String(sim ?? 0) });
        return;
      }
      const m = this.message(thread, person, "out", body, Date.now(), sim ?? 0);
      this.messages.set(thread, [...(this.messages.get(thread) ?? []), m]);
      this.ctx.emit("sms_changed", { item: structuredClone(m), is_new: true, backfill: false, present: false });
      this.ctx.emit("sms_send_changed", { ...req, state: "sent", message_id: m.id });
      this.record("sms_sent", source, { name: person.name ?? address, address, sim: String(sim ?? 0) });
    });
    return req;
  }

  async sms_mark_read(source: DeviceId, thread: string): Promise<void> {
    const list = this.messages.get(thread);
    if (!this.isPhone(source) || !list) return;
    if (!list.some((m) => !m.read)) return;
    this.messages.set(
      thread,
      list.map((m) => ({ ...m, read: true, seq: m.read ? m.seq : ++this.seq })),
    );
    this.ctx.emit("sms_history_changed", { source });
  }

  async list_sms_sims(source: DeviceId): Promise<SimInfo[]> {
    return this.isPhone(source) && this.online(source) ? structuredClone(this.sims) : [];
  }

  async clear_sms_history(source: DeviceId | null): Promise<void> {
    if (source === null || this.isPhone(source)) {
      this.messages.clear();
      this.ctx.emit("sms_history_changed", { source: this.phone });
    }
  }

  async get_sms_settings(): Promise<SmsSettings> {
    return { ...this.smsSettings };
  }

  async update_sms_settings(patch: Partial<SmsSettings>): Promise<SmsSettings> {
    this.smsSettings = { ...this.smsSettings, ...patch };
    return { ...this.smsSettings };
  }

  /**
   * The phone's first import (spec 2.6): its older conversations arrive in bulk (`sms_history_changed`), the
   * newest four first, for `seconds` (0: until stopped by another call with `false`).
   */
  simulateImport(on = true, seconds = 0): void {
    this.knobs.importing = on;
    this.ctx.emit("sms_history_changed", { source: this.phone });
    if (!on) return;
    const started = Date.now();
    const tick = () => {
      if (!this.knobs.importing) return;
      if (seconds > 0 && Date.now() - started >= seconds * 1000) {
        this.knobs.importing = false;
        this.ctx.emit("sms_history_changed", { source: this.phone });
        return;
      }
      this.ctx.emit("sms_history_changed", { source: this.phone });
      this.ctx.after(1500, tick);
    };
    this.ctx.after(1500, tick);
  }

  /** A text arrives from Maya (the Mock data menu, and the simulation). */
  simulateIncomingText(body = "Running ten minutes late, save me a seat?"): void {
    const thread = "t-maya";
    const m = this.message(thread, PEOPLE.maya!, "in", body, Date.now(), 0, { read: false });
    this.messages.set(thread, [...(this.messages.get(thread) ?? []), m]);
    this.ctx.emit("sms_changed", { item: structuredClone(m), is_new: true, backfill: false, present: this.smsSettings.show_from_others });
  }

  // ------------------------------------------------------------ calls

  async list_calls(source: DeviceId | null): Promise<CallInfo[]> {
    return structuredClone(this.calls.filter((c) => source === null || c.source === source));
  }

  private setCalls(calls: CallInfo[], ring = false): void {
    this.calls = calls;
    this.ctx.emit("calls_changed", { source: this.phone, calls: structuredClone(calls), ring });
  }

  private endCall(c: CallInfo, kind: CallRecord["kind"]): void {
    const duration = c.connected_at ? Math.round((Date.now() - c.connected_at) / 1000) : 0;
    this.history.unshift({ source: this.phone, id: `c${++this.seq}`, seq: ++this.seq, number: c.number, contact_name: c.contact_name, kind, time: c.started_at, duration_s: duration, sim: c.sim });
    this.setCalls(this.calls.filter((x) => x.id !== c.id));
    this.ctx.emit("call_history_changed", { source: this.phone });
    const name = c.contact_name ?? c.number ?? "";
    const detail = { name, number: c.number ?? "", contact_name: c.contact_name ?? "", sim: String(c.sim ?? 0) };
    if (kind === "missed") this.record("call_missed", this.phone, detail);
    else if (kind === "incoming") this.record("call_answered", this.phone, { ...detail, seconds: String(duration) });
    else if (kind === "outgoing") this.record("call_outgoing", this.phone, { ...detail, seconds: String(duration) });
  }

  /** A call rings on the phone (the Mock data menu). */
  simulateIncomingCall(who = "maya"): void {
    if (!this.online(this.phone)) return;
    const p = PEOPLE[who] ?? PEOPLE.maya!;
    const c: CallInfo = { source: this.phone, id: `live${++this.seq}`, state: "ringing", direction: "incoming", number: p.number, contact_name: p.name, started_at: Date.now(), connected_at: null, sim: 0, muted: false };
    this.setCalls([...this.calls, c], true);
    this.record("call_incoming", this.phone, { name: p.name ?? p.number, number: p.number, contact_name: p.name ?? "", sim: "0" });
    this.callTimers.push(
      this.ctx.after(45_000, () => {
        const still = this.calls.find((x) => x.id === c.id && x.state === "ringing");
        if (still) this.endCall(still, "missed");
      }),
    );
  }

  async call_control(source: DeviceId, call_id: string, action: CallAction): Promise<void> {
    this.needOnline(source);
    const c = this.calls.find((x) => x.id === call_id);
    if (!c) throw new HubError("That call has ended.", "not_found");
    await new Promise((r) => setTimeout(r, 200));
    switch (action) {
      case "answer":
        this.setCalls(this.calls.map((x) => (x.id === call_id ? { ...x, state: "active", connected_at: Date.now() } : x)));
        break;
      case "decline":
        this.endCall(c, "declined");
        break;
      case "hang_up":
        this.endCall(c, c.direction === "outgoing" ? "outgoing" : c.connected_at ? "incoming" : "missed");
        break;
      case "mute":
      case "unmute":
        this.setCalls(this.calls.map((x) => (x.id === call_id ? { ...x, muted: action === "mute" } : x)));
        break;
      case "silence":
        break;
    }
  }

  async call_dial(source: DeviceId, number: string, sim: number | null): Promise<void> {
    this.needOnline(source);
    const p = Object.values(PEOPLE).find((x) => x.number.replace(/\s/g, "") === number.replace(/\s/g, ""));
    const c: CallInfo = { source, id: `live${++this.seq}`, state: "dialing", direction: "outgoing", number, contact_name: p?.name ?? null, started_at: Date.now(), connected_at: null, sim, muted: false };
    this.setCalls([...this.calls, c]);
    this.callTimers.push(
      this.ctx.after(2600, () => {
        if (this.calls.some((x) => x.id === c.id)) this.setCalls(this.calls.map((x) => (x.id === c.id ? { ...x, state: "active", connected_at: Date.now() } : x)));
      }),
    );
  }

  async list_call_history(source: DeviceId, before_time: number | null, before_id: string | null, limit: number, query: string | null): Promise<CallRecord[]> {
    if (!this.isPhone(source)) return [];
    const n = limit === 0 ? 50 : Math.min(limit, 500);
    const q = query?.toLowerCase() ?? "";
    let list = [...this.history].sort((a, b) => b.time - a.time || (a.id < b.id ? 1 : -1));
    if (q) list = list.filter((r) => `${r.contact_name ?? ""} ${r.number ?? ""}`.toLowerCase().includes(q));
    if (before_time !== null) list = list.filter((r) => r.time < before_time || (r.time === before_time && before_id !== null && r.id < before_id));
    return structuredClone(list.slice(0, n));
  }

  // ------------------------------------------------------------ media

  async list_media(): Promise<MediaState[]> {
    return [...this.media.values()].filter((m) => this.online(m.source)).map((m) => structuredClone(m));
  }

  private emitMedia(source: DeviceId): void {
    const m = this.media.get(source);
    if (m) this.ctx.emit("media_changed", structuredClone({ ...m, updated_at: Date.now() }));
  }

  private tickMedia(): void {
    // A playing track that reached its end gives way to the next one on the album (checked every 5 s).
    const m = this.media.get(this.phone);
    const s = m?.sessions[0];
    if (m && s && s.state === "playing" && s.duration_ms && s.position_ms !== null) {
      const now = Date.now();
      if (s.position_ms + (now - s.position_at) * s.rate >= s.duration_ms) {
        const next = NEXT_TRACK[s.title] ?? "Slow Tide";
        m.sessions = [{ ...s, title: next, position_ms: 0, position_at: now, duration_ms: 200_000 + (next.length % 7) * 9_000, art: `art-${next}` }, ...m.sessions.slice(1)];
        this.emitMedia(this.phone);
      }
    }
    this.ctx.after(5_000, () => this.tickMedia());
  }

  async media_command(source: DeviceId, session_id: string, action: MediaAction, position_ms: number | null): Promise<void> {
    this.needOnline(source);
    const m = this.media.get(source);
    const s = m?.sessions.find((x) => x.id === session_id);
    if (!m || !s) throw new HubError("Nothing plays there any more.", "not_found");
    if (action === "seek" && position_ms === null) throw new HubError("seek needs a position", "invalid_argument");
    const now = Date.now();
    const pos = s.position_ms === null ? null : s.state === "playing" ? s.position_ms + (now - s.position_at) * s.rate : s.position_ms;
    const next = { ...s, position_ms: pos === null ? null : Math.round(pos), position_at: now };
    if (action === "play" || (action === "toggle" && s.state !== "playing")) next.state = "playing";
    else if (action === "pause" || action === "toggle" || action === "stop") next.state = "paused";
    else if (action === "seek") next.position_ms = position_ms;
    else if (action === "next" || action === "previous") next.position_ms = 0;
    this.ctx.after(160, () => {
      m.sessions = m.sessions.map((x) => (x.id === session_id ? next : x));
      this.emitMedia(source);
    });
  }

  async set_media_volume(source: DeviceId, level: number): Promise<void> {
    this.needOnline(source);
    const m = this.media.get(source);
    if (!m?.volume) return;
    m.volume = { ...m.volume, level: Math.max(0, Math.min(m.volume.max, Math.round(level))) };
    this.ctx.after(120, () => this.emitMedia(source));
  }

  async media_art_url(hash: string): Promise<string | null> {
    return picture(hash, 192, 192);
  }

  /** Only the device's current session stays (review: one session playing). */
  onlyCurrentSession(source: DeviceId = this.phone): void {
    const m = this.media.get(source);
    if (!m) return;
    m.sessions = m.sessions.slice(0, 1);
    this.emitMedia(source);
  }

  /** Nothing plays on the phone any more (the Mock data menu). */
  stopMedia(source: DeviceId = this.phone): void {
    const m = this.media.get(source);
    if (!m) return;
    m.sessions = [];
    this.emitMedia(source);
  }

  // ------------------------------------------------------------ storage

  /** Review knobs for the Files paper: copies that crawl (the progress toast stays), a quick look that waits. */
  readonly files = { slowCopy: false, slowOpen: false };

  async get_storage_settings(): Promise<StorageSettings> {
    return structuredClone(this.storageSettings);
  }

  async update_storage_settings(patch: Partial<StorageSettings>): Promise<StorageSettings> {
    this.storageSettings = { ...this.storageSettings, ...structuredClone(patch) };
    return structuredClone(this.storageSettings);
  }

  async storage_roots(device_id: DeviceId): Promise<StorageRoot[]> {
    this.needOnline(device_id);
    await new Promise((r) => setTimeout(r, 120));
    if (device_id === this.phone) {
      if (this.knobs.limitedFiles) {
        return [
          { id: "photos", name: "Photos and videos", kind: "folder", total: null, free: null, writable: false },
          { id: "music", name: "Music and audio", kind: "folder", total: null, free: null, writable: false },
        ];
      }
      return [
        { id: "int", name: "Internal storage", kind: "internal", total: 128_000_000_000, free: 41_200_000_000, writable: true },
        { id: "usb", name: "USB drive", kind: "removable", total: 64_000_000_000, free: 22_500_000_000, writable: true },
      ];
    }
    if (device_id === this.laptop) return [{ id: "received", name: "Received files", kind: "folder", total: 512_000_000_000, free: 188_000_000_000, writable: true }];
    throw new HubError("the device serves nothing (storage is switched off there, or its AxiHub is older)", "failed");
  }

  private findNode(device_id: DeviceId, root: string, path: string): Node[] | null {
    const tree = this.trees.get(device_id) ?? [];
    const named = (n: string) => tree.find((x) => x.entry.name === n)?.children ?? [];
    const top = root === "usb" ? smallTree("") : root === "photos" ? named("DCIM") : root === "music" ? named("Music") : tree;
    if (!path) return top;
    let level = top;
    let acc = "";
    for (const part of path.split("/")) {
      acc = acc ? `${acc}/${part}` : part;
      const n = level.find((x) => x.entry.name === part && x.entry.dir);
      if (!n) return null;
      level = n.children ?? [];
    }
    return level;
  }

  async storage_list(device_id: DeviceId, root: string, path: string, cursor: string | null, limit: number, sort: StorageSort, descending: boolean): Promise<StorageListing> {
    this.needOnline(device_id);
    await new Promise((r) => setTimeout(r, path.startsWith("Recordings") ? 1600 : 180));
    const level = this.findNode(device_id, root, path);
    if (!level) throw new HubError("that folder is not there", "not_found");
    const entries = level.map((n) => n.entry);
    const cmp = (a: StorageEntry, b: StorageEntry) => (sort === "name" ? a.name.localeCompare(b.name) : sort === "size" ? a.size - b.size : a.modified - b.modified);
    entries.sort((a, b) => Number(b.dir) - Number(a.dir) || (descending ? -cmp(a, b) : cmp(a, b)));
    const from = Number(cursor ?? 0) || 0;
    const n = limit === 0 ? 200 : Math.min(limit, 500);
    const page = entries.slice(from, from + n);
    return { root, path, entries: structuredClone(page), next: from + n < entries.length ? String(from + n) : null };
  }

  async storage_thumbnail_url(_device_id: DeviceId, root: string, path: string, max_px: number): Promise<string | null> {
    await new Promise((r) => setTimeout(r, 60 + Math.random() * 200));
    return picture(`${root}/${path}`, Math.min(max_px, 320), Math.round(Math.min(max_px, 320) * 0.75));
  }

  async storage_fetch(device_id: DeviceId, root: string, paths: string[], dest_dir: string | null): Promise<Transfer> {
    this.needOnline(device_id);
    const level = (p: string) => this.findNode(device_id, root, p.split("/").slice(0, -1).join("/"))?.find((n) => n.entry.path === p)?.entry;
    const items = paths.map((p) => level(p)).filter((e): e is StorageEntry => !!e).map((e) => ({ name: e.name, size: e.size, mime: e.mime }));
    const total = items.reduce((a, i) => a + i.size, 0);
    const t: Transfer = { id: `fetch-${++this.seq}`, peer: device_id, direction: "incoming", items, bytes_total: total, bytes_done: 0, state: "transferring", error: null, saved_paths: [], started_at: Date.now(), origin: "storage" };
    this.ctx.trackTransfer(t);
    let done = 0;
    const step = () => {
      done = Math.min(total, done + (this.files.slowCopy ? Math.max(1, Math.round(total * 0.37)) : 2_400_000));
      const finished = done >= total;
      const next: Transfer = { ...t, bytes_done: done, state: finished ? "done" : "transferring", saved_paths: finished ? items.map((i) => `${dest_dir ?? "C:\\Users\\you\\Downloads\\AxiHub"}\\${i.name}`) : [] };
      this.ctx.trackTransfer(next);
      this.ctx.emit("transfer_changed", next);
      if (finished) this.record("files_received", device_id, { count: String(items.length), bytes: String(total), first_name: items[0]?.name ?? "" });
      else if (!this.files.slowCopy) this.ctx.after(250, step);
    };
    this.ctx.after(250, step);
    return t;
  }

  async storage_open(device_id: DeviceId, root: string, path: string): Promise<{ path: string; url: string }> {
    this.needOnline(device_id);
    await new Promise((r) => setTimeout(r, this.files.slowOpen ? 600_000 : 700));
    const isPicture = /\.(jpe?g|png)$/i.test(path);
    return { path: `C:\\Users\\you\\AppData\\Roaming\\AxiHub\\open\\${path.split("/").pop()}`, url: isPicture ? (picture(`${root}/${path}`, 1200, 900) ?? "") : "" };
  }

  async send_files_to(device_id: DeviceId, paths: string[], _root: string, dir_path: string): Promise<Transfer> {
    this.needOnline(device_id);
    const items = paths.map((p) => ({ name: p.split(/[\\/]/).pop() ?? p, size: 1_200_000, mime: null }));
    const t: Transfer = { id: `put-${++this.seq}`, peer: device_id, direction: "outgoing", items, bytes_total: items.length * 1_200_000, bytes_done: 0, state: "transferring", error: null, saved_paths: [], started_at: Date.now(), origin: "send" };
    this.ctx.trackTransfer(t);
    this.ctx.after(900, () => {
      const done: Transfer = { ...t, bytes_done: t.bytes_total, state: "done" };
      this.ctx.trackTransfer(done);
      this.ctx.emit("transfer_changed", done);
    });
    void dir_path;
    return t;
  }

  // ------------------------------------------------------------ the screen without debugging

  async screen_session_start(device_id: DeviceId, audio: boolean): Promise<ScreenSessionStart> {
    this.needOnline(device_id);
    const existing = this.screen.get(device_id);
    if (existing && existing.state !== "ended") return { url: `mock:${device_id}`, stream_id: `basic.${device_id}`, session: structuredClone(existing) };
    const s: ScreenSession = { id: `scr${++this.seq}`, peer: device_id, role: "viewer", state: "requesting", width: 0, height: 0, rotation: 0, codec: "h264", audio, control: this.knobs.viewOnly ? "none" : "touch", error: null, started_at: Date.now() };
    this.screen.set(device_id, s);
    const step = (patch: Partial<ScreenSession>, ms: number) =>
      this.ctx.after(ms, () => {
        const cur = this.screen.get(device_id);
        if (!cur || cur.id !== s.id || cur.state === "ended") return;
        const next = { ...cur, ...patch };
        this.screen.set(device_id, next);
        this.ctx.emit("screen_session_changed", structuredClone(next));
      });
    step({ state: "awaiting_consent" }, 300);
    const answer = this.knobs.screenAnswer;
    if (answer === "busy") step({ state: "ended", error: "busy: another device is viewing this screen" }, 500);
    else if (answer === "decline") step({ state: "ended", error: "declined" }, 2600);
    else if (answer === "ignore") step({ state: "ended", error: "no answer" }, 60_000);
    else {
      step({ state: "starting" }, 2600);
      step({ state: "live", width: 1080, height: 2400 }, 3000);
    }
    return { url: `mock:${device_id}`, stream_id: `basic.${device_id}`, session: structuredClone(s) };
  }

  async screen_session_stop(session_id: string): Promise<void> {
    for (const [id, s] of this.screen) {
      if (s.id !== session_id || s.state === "ended") continue;
      const next: ScreenSession = { ...s, state: "ended", error: null };
      this.screen.set(id, next);
      this.ctx.emit("screen_session_changed", structuredClone(next));
      if (s.state === "live") this.record("screen_viewed", id, { seconds: String(Math.round((Date.now() - s.started_at) / 1000)) });
    }
  }

  async list_screen_sessions(): Promise<ScreenSession[]> {
    return [...this.screen.values()].filter((s) => s.state !== "ended").map((s) => structuredClone(s));
  }

  /** The phone stops sharing from its own side (the Mock data menu). */
  simulateScreenEnd(device_id: DeviceId = this.phone): void {
    const s = this.screen.get(device_id);
    if (!s || s.state === "ended") return;
    const next: ScreenSession = { ...s, state: "ended", error: "stopped on the device" };
    this.screen.set(device_id, next);
    this.ctx.emit("screen_session_changed", structuredClone(next));
  }

  /** The device goes offline: its calls and media go (contract: an empty list on disconnect). */
  onDeviceOffline(id: DeviceId): void {
    if (id === this.phone && this.calls.length) this.setCalls([]);
    if (this.media.has(id)) this.ctx.emit("media_changed", { source: id, sessions: [], volume: null, updated_at: Date.now() });
  }
}

export const MOCK_PEOPLE = PEOPLE;
