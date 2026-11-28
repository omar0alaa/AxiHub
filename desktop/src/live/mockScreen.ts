/**
 * MOCK. A simulated Android screen for the mock backend: drawn on the live layer's canvas the way a real
 * stream is, so the device page, the remote and pop-out windows can be reviewed without a device. It answers
 * taps (open an app), drags and the wheel (scroll), typing (into the open app's reply line), and the remote's
 * keys (Back, Home, Recent apps, volume, power). Synthetic content only.
 */
import { fitRect, toFramePoint } from "../screen-player/geometry";
import type { DeviceAction, InputMode } from "../screen-player";
import type { PlayerHandle, SourceStatus } from "./players";

interface MockApp {
  name: string;
  mono: string;
  bg: string;
  fg: string;
  rows: [string, string][];
}

const APPS: MockApp[] = [
  { name: "Messages", mono: "M", bg: "#3D7BF7", fg: "#fff", rows: [["Sam", "On my way, ten minutes"], ["Dentist", "Reminder: Thursday 09:30"], ["Alex", "Can you send the photos?"], ["Courier", "Your parcel arrives today"], ["Mum", "Call me when you are free"]] },
  { name: "Mail", mono: "G", bg: "#EA4335", fg: "#fff", rows: [["Northwind Energy", "Your statement is ready"], ["Rail tickets", "Booking confirmed for Friday"], ["Team", "Notes from today's sync"], ["Library", "Two books are due soon"]] },
  { name: "Calendar", mono: "C", bg: "#ffffff", fg: "#1A73E8", rows: [["Team stand-up", "10:00 to 10:15"], ["Lunch", "12:30 · The usual place"], ["Yoga", "18:00 to 19:00"]] },
  { name: "Photos", mono: "P", bg: "#F4B400", fg: "#3a2a00", rows: [["Today", "12 photos"], ["Yesterday", "3 photos"], ["Last week", "48 photos"]] },
  { name: "Music", mono: "S", bg: "#1ED760", fg: "#0b0b0b", rows: [["Now playing", "Track 4 · Album"], ["Liked songs", "312 songs"], ["Daily mix", "50 songs"]] },
  { name: "Notes", mono: "N", bg: "#FFCC33", fg: "#3a2a00", rows: [["Shopping", "Milk, bread, coffee"], ["Ideas", "Desk lamp for the study"], ["Trip", "Pack the charger"]] },
  { name: "Clock", mono: "C", bg: "#2B2B2B", fg: "#fff", rows: [["07:00", "Weekdays"], ["09:30", "Saturday"]] },
  { name: "Settings", mono: "S", bg: "#5F6368", fg: "#fff", rows: [["Network", "Wi-Fi"], ["Display", "Brightness, dark theme"], ["Battery", "64%"], ["Developer options", "Wireless debugging"]] },
  { name: "Files", mono: "F", bg: "#2F7D6D", fg: "#fff", rows: [["Downloads", "14 files"], ["Documents", "6 files"], ["Pictures", "220 files"]] },
  { name: "Weather", mono: "W", bg: "#4C8DFF", fg: "#fff", rows: [["Now", "Clear · 24°"], ["Tonight", "Mild · 18°"], ["Tomorrow", "Sunny · 27°"]] },
  { name: "Camera", mono: "C", bg: "#E8EAED", fg: "#202124", rows: [["Photo", ""], ["Video", ""]] },
  { name: "AxiHub", mono: "A", bg: "#16171A", fg: "#fff", rows: [["This phone", "Connected to Study PC"], ["Devices", "3 paired"]] },
];

type ScreenName = "home" | "app" | "recents";

export interface MockPlayerOptions {
  canvas: HTMLCanvasElement;
  kind: "phone" | "tablet";
  name: string;
  mode: InputMode;
  onStatus: (s: SourceStatus) => void;
}

export class MockScreenPlayer implements PlayerHandle {
  private readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;
  private readonly W: number;
  private readonly H: number;
  private readonly kind: "phone" | "tablet";
  private mode: InputMode;
  private readonly onStatus: (s: SourceStatus) => void;
  private screen: ScreenName = "home";
  private app = 0;
  private recent: number[] = [];
  private scroll = 0;
  private typed = "";
  private volume = 7;
  private volumeUntil = 0;
  private awake = true;
  private selecting: { from: number; to: number } | null = null;
  private drag: { y: number; scroll: number; moved: boolean } | null = null;
  private raf = 0;
  private timers: number[] = [];
  private ro: ResizeObserver | null = null;
  private destroyed = false;
  private playing = false;
  private readonly cleanup: (() => void)[] = [];

  constructor(o: MockPlayerOptions) {
    this.canvas = o.canvas;
    const ctx = o.canvas.getContext("2d");
    if (!ctx) throw new Error("No 2D context");
    this.ctx = ctx;
    this.kind = o.kind;
    this.W = o.kind === "tablet" ? 1920 : 1080;
    this.H = o.kind === "tablet" ? 1288 : 2400;
    this.mode = o.mode;
    this.onStatus = o.onStatus;
  }

  private status(state: SourceStatus["state"], message: string | null = null) {
    this.onStatus({ state, message, width: this.W, height: this.H, deviceAwake: this.awake, pointerLocked: false, inputMode: this.mode });
  }

  start() {
    if (this.canvas.tabIndex < 0) this.canvas.tabIndex = 0;
    this.canvas.style.touchAction = "none";
    this.status("connecting");
    this.timers.push(window.setTimeout(() => this.status("waiting"), 250));
    this.timers.push(
      window.setTimeout(() => {
        this.playing = true;
        this.draw();
        this.status("playing");
      }, 1100),
    );
    this.ro = new ResizeObserver(() => this.invalidate());
    this.ro.observe(this.canvas);
    const on = <K extends keyof HTMLElementEventMap>(t: K, fn: (e: HTMLElementEventMap[K]) => void, opts?: AddEventListenerOptions) => {
      this.canvas.addEventListener(t, fn as EventListener, opts);
      this.cleanup.push(() => this.canvas.removeEventListener(t, fn as EventListener, opts));
    };
    on("pointerdown", (e) => this.down(e));
    on("pointermove", (e) => this.move(e));
    on("pointerup", (e) => this.up(e));
    on("pointercancel", () => (this.drag = null));
    on("wheel", (e) => this.wheel(e), { passive: false });
    on("contextmenu", (e) => e.preventDefault());
    on("keydown", (e) => this.key(e));
  }

  destroy() {
    if (this.destroyed) return;
    this.destroyed = true;
    for (const t of this.timers) window.clearTimeout(t);
    if (this.raf) cancelAnimationFrame(this.raf);
    this.ro?.disconnect();
    for (const c of this.cleanup) c();
  }

  /** Review hook: the stream stops unexpectedly. */
  simulateDrop() {
    this.status("ended", "The phone stopped answering.");
  }

  /** Review hook: the device's own screen goes off. */
  simulateSleep(asleep: boolean) {
    this.awake = !asleep;
    this.invalidate();
    this.status("playing");
  }

  setInputMode(mode: InputMode) {
    this.mode = mode;
    this.selecting = null;
    if (this.playing) this.status("playing");
  }

  action(name: DeviceAction) {
    if (!this.awake && name !== "power") {
      this.awake = true;
      this.status("playing");
    }
    switch (name) {
      case "back":
        if (this.screen === "app" && this.typed) this.typed = "";
        else this.screen = "home";
        break;
      case "home":
        this.screen = "home";
        break;
      case "app_switch":
        this.screen = this.screen === "recents" ? "home" : "recents";
        break;
      case "volume_up":
      case "volume_down":
        this.volume = Math.max(0, Math.min(15, this.volume + (name === "volume_up" ? 1 : -1)));
        this.volumeUntil = performance.now() + 1400;
        this.timers.push(window.setTimeout(() => this.invalidate(), 1450));
        break;
      case "power":
        this.awake = !this.awake;
        this.status("playing");
        break;
      default:
        break;
    }
    this.invalidate();
  }

  setScreenPower() {
    // The device's own display; the picture on this computer does not change.
  }

  async enableAudio() {
    return "no-audio";
  }

  // ---------------------------------------------------------------- input

  private point(e: { clientX: number; clientY: number }) {
    const r = this.canvas.getBoundingClientRect();
    return toFramePoint(e.clientX - r.left, e.clientY - r.top, r.width, r.height, this.W, this.H);
  }

  private down(e: PointerEvent) {
    this.canvas.focus({ preventScroll: true });
    if (e.button === 2) {
      e.preventDefault();
      this.action("back");
      return;
    }
    if (e.button === 1) {
      e.preventDefault();
      this.action("home");
      return;
    }
    if (e.button !== 0) return;
    const p = this.point(e);
    if (!p.inside) return;
    e.preventDefault();
    this.canvas.setPointerCapture(e.pointerId);
    if (!this.awake) {
      this.awake = true;
      this.status("playing");
      this.invalidate();
      return;
    }
    this.drag = { y: p.y, scroll: this.scroll, moved: false };
    if (this.mode === "mouse" && this.screen === "app") {
      const row = this.rowAt(p.y);
      this.selecting = row >= 0 ? { from: row, to: row } : null;
      this.invalidate();
    }
  }

  private move(e: PointerEvent) {
    if (!this.drag) return;
    const p = this.point(e);
    const dy = p.y - this.drag.y;
    if (Math.abs(dy) > 12) this.drag.moved = true;
    if (this.mode === "mouse") {
      if (this.selecting) {
        const row = this.rowAt(p.y);
        if (row >= 0) this.selecting.to = row;
        this.invalidate();
      }
      return;
    }
    if (this.screen === "app") {
      this.scroll = Math.max(0, Math.min(this.maxScroll(), this.drag.scroll - dy));
      this.invalidate();
    }
  }

  private up(e: PointerEvent) {
    const d = this.drag;
    this.drag = null;
    if (!d || d.moved) return;
    const p = this.point(e);
    this.tap(p.x, p.y);
  }

  private wheel(e: WheelEvent) {
    e.preventDefault();
    if (this.screen !== "app") return;
    this.scroll = Math.max(0, Math.min(this.maxScroll(), this.scroll + e.deltaY * 2));
    this.invalidate();
  }

  private key(e: KeyboardEvent) {
    if (e.key === "Escape") return;
    if (this.screen !== "app") return;
    if (e.key === "Backspace") {
      this.typed = this.typed.slice(0, -1);
    } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      this.typed = (this.typed + e.key).slice(-40);
    } else return;
    e.preventDefault();
    this.invalidate();
  }

  private tap(x: number, y: number) {
    if (this.screen === "home") {
      const i = this.iconAt(x, y);
      if (i >= 0) this.openApp(i);
    } else if (this.screen === "recents") {
      const cards = this.recentCards();
      const hit = cards.find((c) => x >= c.x && x <= c.x + c.w && y >= c.y && y <= c.y + c.h);
      if (hit) this.openApp(hit.app);
      else this.screen = "home";
    } else if (this.screen === "app" && this.mode === "mouse") {
      this.selecting = null;
    }
    this.invalidate();
  }

  private openApp(i: number) {
    this.app = i;
    this.screen = "app";
    this.scroll = 0;
    this.typed = "";
    this.selecting = null;
    this.recent = [i, ...this.recent.filter((r) => r !== i)].slice(0, 4);
  }

  // ---------------------------------------------------------------- layout (frame pixels)

  private get unit() {
    return this.kind === "tablet" ? 1.2 : 1;
  }

  private grid() {
    const cols = this.kind === "tablet" ? 5 : 4;
    const rows = this.kind === "tablet" ? 2 : 3;
    const size = this.kind === "tablet" ? 120 : 170;
    const gapX = this.kind === "tablet" ? 80 : (this.W - cols * size) / (cols + 1);
    const top = this.kind === "tablet" ? 240 : this.H * 0.5;
    const left = this.kind === "tablet" ? this.W - cols * (size + gapX) - 60 : gapX;
    const gapY = this.kind === "tablet" ? 110 : 100;
    return { cols, rows, size, gapX, gapY, top, left };
  }

  private iconAt(x: number, y: number): number {
    const g = this.grid();
    for (let i = 0; i < g.cols * g.rows; i++) {
      const c = i % g.cols;
      const r = Math.floor(i / g.cols);
      const ix = g.left + c * (g.size + g.gapX);
      const iy = g.top + r * (g.size + g.gapY);
      if (x >= ix && x <= ix + g.size && y >= iy && y <= iy + g.size) return i % APPS.length;
    }
    // the dock
    const dock = this.dock();
    for (let i = 0; i < 4; i++) {
      const ix = dock.x + dock.pad + i * (dock.size + dock.gap);
      if (x >= ix && x <= ix + dock.size && y >= dock.y && y <= dock.y + dock.h) return [0, 1, 3, 10][i]!;
    }
    return -1;
  }

  private dock() {
    const size = this.kind === "tablet" ? 110 : 150;
    const gap = this.kind === "tablet" ? 60 : 70;
    const pad = 40;
    const w = 4 * size + 3 * gap + pad * 2;
    const h = size + 50;
    return { x: (this.W - w) / 2, y: this.H - h - (this.kind === "tablet" ? 70 : 140), w, h, size, gap, pad };
  }

  private rowH() {
    return (this.kind === "tablet" ? 150 : 210) * 1;
  }

  private listTop() {
    return this.kind === "tablet" ? 260 : 380;
  }

  private rowAt(y: number): number {
    const i = Math.floor((y + this.scroll - this.listTop()) / this.rowH());
    return i >= 0 && i < this.rows().length ? i : -1;
  }

  private rows(): [string, string][] {
    const base = APPS[this.app]!.rows;
    const out: [string, string][] = [];
    for (let i = 0; i < 4; i++) out.push(...base);
    return out;
  }

  private maxScroll() {
    return Math.max(0, this.listTop() + this.rows().length * this.rowH() - (this.H - 260));
  }

  private recentCards() {
    const n = Math.max(1, this.recent.length);
    const w = this.kind === "tablet" ? 460 : 620;
    const h = this.kind === "tablet" ? 320 : 1100;
    const gap = 60;
    const total = n * w + (n - 1) * gap;
    const x0 = (this.W - total) / 2;
    return this.recent.map((app, i) => ({ app, x: x0 + i * (w + gap), y: (this.H - h) / 2, w, h }));
  }

  // ---------------------------------------------------------------- drawing

  private invalidate() {
    if (!this.playing || this.destroyed || this.raf) return;
    this.raf = requestAnimationFrame(() => {
      this.raf = 0;
      this.draw();
    });
  }

  private draw() {
    const c = this.canvas;
    const ratio = window.devicePixelRatio || 1;
    const cw = Math.max(1, Math.round(c.clientWidth * ratio));
    const ch = Math.max(1, Math.round(c.clientHeight * ratio));
    if (c.width !== cw || c.height !== ch) {
      c.width = cw;
      c.height = ch;
    }
    const ctx = this.ctx;
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.fillStyle = "#000";
    ctx.fillRect(0, 0, cw, ch);
    const r = fitRect(cw, ch, this.W, this.H);
    if (!r.w) return;
    ctx.setTransform(r.w / this.W, 0, 0, r.h / this.H, r.x, r.y);
    ctx.save();
    ctx.beginPath();
    ctx.rect(0, 0, this.W, this.H);
    ctx.clip();
    if (!this.awake) {
      ctx.fillStyle = "#000";
      ctx.fillRect(0, 0, this.W, this.H);
      ctx.restore();
      return;
    }
    if (this.screen === "app") this.drawApp(ctx);
    else {
      this.drawWallpaper(ctx);
      if (this.screen === "home") this.drawHome(ctx);
      else this.drawRecents(ctx);
    }
    this.drawStatusBar(ctx, this.screen === "app");
    this.drawNavPill(ctx, this.screen === "app");
    if (performance.now() < this.volumeUntil) this.drawVolume(ctx);
    ctx.restore();
  }

  private font(px: number, weight = 500) {
    return `${weight} ${px}px "Segoe UI", Roboto, system-ui, sans-serif`;
  }

  private drawWallpaper(ctx: CanvasRenderingContext2D) {
    const { W, H } = this;
    const sky = ctx.createLinearGradient(0, 0, 0, H);
    if (this.kind === "tablet") {
      sky.addColorStop(0, "#8DB6D6");
      sky.addColorStop(0.45, "#D7E6EE");
      sky.addColorStop(0.46, "#3E6B4A");
      sky.addColorStop(0.62, "#2F5640");
      sky.addColorStop(0.63, "#5A86A0");
      sky.addColorStop(1, "#24465C");
    } else {
      sky.addColorStop(0, "#6F9CC4");
      sky.addColorStop(0.42, "#E8CDA8");
      sky.addColorStop(1, "#C9783E");
    }
    ctx.fillStyle = sky;
    ctx.fillRect(0, 0, W, H);
    if (this.kind === "tablet") {
      ctx.fillStyle = "rgba(255,255,255,.10)";
      for (let i = 0; i < 6; i++) ctx.fillRect(0, H * 0.66 + i * 70, W, 4);
      return;
    }
    const dune = (y: number, amp: number, color: string) => {
      ctx.fillStyle = color;
      ctx.beginPath();
      ctx.moveTo(0, H);
      ctx.lineTo(0, y);
      ctx.bezierCurveTo(W * 0.3, y - amp, W * 0.55, y + amp * 0.6, W, y - amp * 0.4);
      ctx.lineTo(W, H);
      ctx.closePath();
      ctx.fill();
    };
    dune(H * 0.52, 120, "#D9965A");
    dune(H * 0.64, 160, "#C47A3E");
    dune(H * 0.78, 120, "#A85E2C");
  }

  private drawStatusBar(ctx: CanvasRenderingContext2D, onLight: boolean) {
    const u = this.unit;
    ctx.fillStyle = onLight ? "#202124" : "#fff";
    ctx.font = this.font(38 * u, 600);
    ctx.textBaseline = "middle";
    const d = new Date();
    const time = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
    ctx.textAlign = "left";
    ctx.fillText(time, 56, 60 * u);
    ctx.textAlign = "right";
    ctx.fillText("64", this.W - 56, 60 * u);
    ctx.strokeStyle = ctx.fillStyle;
    ctx.lineWidth = 4;
    ctx.strokeRect(this.W - 170, 44 * u, 58, 30 * u);
    ctx.fillRect(this.W - 166, 48 * u, 36, 22 * u);
  }

  private drawNavPill(ctx: CanvasRenderingContext2D, onLight: boolean) {
    ctx.fillStyle = onLight ? "rgba(32,33,36,.55)" : "rgba(255,255,255,.85)";
    const w = this.kind === "tablet" ? 220 : 300;
    this.round(ctx, (this.W - w) / 2, this.H - 40, w, 12, 6);
    ctx.fill();
  }

  private drawHome(ctx: CanvasRenderingContext2D) {
    const { W, H } = this;
    const d = new Date();
    const time = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
    ctx.fillStyle = "#fff";
    ctx.textAlign = "left";
    ctx.textBaseline = "alphabetic";
    if (this.kind === "tablet") {
      ctx.font = this.font(200, 300);
      ctx.fillText(time, 90, 300);
      ctx.font = this.font(40, 500);
      ctx.fillText(d.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" }), 96, 370);
    } else {
      ctx.font = this.font(260, 300);
      ctx.fillText(time, 80, H * 0.2);
      ctx.font = this.font(46, 500);
      ctx.fillText(d.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" }), 88, H * 0.2 + 80);
    }
    const g = this.grid();
    for (let i = 0; i < g.cols * g.rows; i++) {
      const a = APPS[i % APPS.length]!;
      const c = i % g.cols;
      const r = Math.floor(i / g.cols);
      this.icon(ctx, a, g.left + c * (g.size + g.gapX), g.top + r * (g.size + g.gapY), g.size, true);
    }
    const dock = this.dock();
    ctx.fillStyle = "rgba(255,255,255,.22)";
    this.round(ctx, dock.x, dock.y, dock.w, dock.h, 60);
    ctx.fill();
    [0, 1, 3, 10].forEach((ai, i) => this.icon(ctx, APPS[ai]!, dock.x + dock.pad + i * (dock.size + dock.gap), dock.y + 25, dock.size, false));
    void W;
  }

  private icon(ctx: CanvasRenderingContext2D, a: MockApp, x: number, y: number, size: number, label: boolean) {
    ctx.fillStyle = a.bg;
    this.round(ctx, x, y, size, size, size * 0.24);
    ctx.fill();
    ctx.fillStyle = a.fg;
    ctx.font = this.font(size * 0.42, 700);
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(a.mono, x + size / 2, y + size / 2 + 2);
    if (label) {
      ctx.fillStyle = "#fff";
      ctx.font = this.font(size * 0.2, 500);
      ctx.textBaseline = "top";
      ctx.fillText(a.name, x + size / 2, y + size + 14);
    }
  }

  private drawApp(ctx: CanvasRenderingContext2D) {
    const a = APPS[this.app]!;
    const { W, H } = this;
    const u = this.unit;
    ctx.fillStyle = "#F6F7F9";
    ctx.fillRect(0, 0, W, H);
    const top = this.listTop();
    const rows = this.rows();
    const rh = this.rowH();
    ctx.save();
    ctx.beginPath();
    ctx.rect(0, top - 20, W, H - top - 220);
    ctx.clip();
    rows.forEach(([t, s], i) => {
      const y = top + i * rh - this.scroll;
      if (y < top - rh || y > H) return;
      const sel = this.selecting && i >= Math.min(this.selecting.from, this.selecting.to) && i <= Math.max(this.selecting.from, this.selecting.to);
      ctx.fillStyle = sel ? "#CFE0FF" : "#fff";
      this.round(ctx, 40, y + 10, W - 80, rh - 20, 36);
      ctx.fill();
      ctx.fillStyle = a.bg;
      ctx.beginPath();
      ctx.arc(40 + 70 * u, y + rh / 2, 42 * u, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = a.fg;
      ctx.font = this.font(36 * u, 700);
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText((t[0] ?? "?").toUpperCase(), 40 + 70 * u, y + rh / 2 + 2);
      ctx.textAlign = "left";
      ctx.fillStyle = "#202124";
      ctx.font = this.font(44 * u, 600);
      ctx.fillText(t, 40 + 140 * u, y + rh / 2 - 26 * u);
      ctx.fillStyle = "#5F6368";
      ctx.font = this.font(38 * u, 400);
      ctx.fillText(s, 40 + 140 * u, y + rh / 2 + 28 * u);
    });
    ctx.restore();
    // header
    ctx.fillStyle = "#F6F7F9";
    ctx.fillRect(0, 0, W, top - 30);
    ctx.fillStyle = "#202124";
    ctx.font = this.font(78 * u, 600);
    ctx.textAlign = "left";
    ctx.textBaseline = "alphabetic";
    ctx.fillText(a.name, 60, top - 90);
    // reply line
    ctx.fillStyle = "#fff";
    this.round(ctx, 40, H - 200, W - 80, 110, 55);
    ctx.fill();
    ctx.fillStyle = this.typed ? "#202124" : "#80868B";
    ctx.font = this.font(40 * u, 400);
    ctx.textBaseline = "middle";
    ctx.fillText(this.typed ? `${this.typed}|` : "Type a message", 100, H - 145);
  }

  private drawRecents(ctx: CanvasRenderingContext2D) {
    ctx.fillStyle = "rgba(0,0,0,.45)";
    ctx.fillRect(0, 0, this.W, this.H);
    const cards = this.recentCards();
    if (!cards.length) {
      ctx.fillStyle = "#fff";
      ctx.font = this.font(48, 500);
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText("No recent apps", this.W / 2, this.H / 2);
      return;
    }
    for (const c of cards) {
      const a = APPS[c.app]!;
      ctx.fillStyle = "#F6F7F9";
      this.round(ctx, c.x, c.y, c.w, c.h, 40);
      ctx.fill();
      ctx.fillStyle = a.bg;
      this.round(ctx, c.x + 30, c.y + 30, 90, 90, 22);
      ctx.fill();
      ctx.fillStyle = "#202124";
      ctx.font = this.font(46, 600);
      ctx.textAlign = "left";
      ctx.textBaseline = "middle";
      ctx.fillText(a.name, c.x + 140, c.y + 75);
    }
  }

  private drawVolume(ctx: CanvasRenderingContext2D) {
    const h = this.kind === "tablet" ? 520 : 760;
    const x = this.W - 140;
    const y = (this.H - h) / 2;
    ctx.fillStyle = "rgba(32,33,36,.85)";
    this.round(ctx, x, y, 90, h, 45);
    ctx.fill();
    const f = this.volume / 15;
    ctx.fillStyle = "#8AB4F8";
    this.round(ctx, x + 12, y + 12 + (h - 24) * (1 - f), 66, (h - 24) * f, 33);
    ctx.fill();
  }

  private round(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
    ctx.beginPath();
    ctx.roundRect(x, y, w, Math.max(0, h), Math.min(r, w / 2, Math.max(0, h) / 2));
  }
}
