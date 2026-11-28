/**
 * What the desktop shell itself offers the UI, apart from the core: native file and folder
 * pickers, files dropped on the window, "show in folder", opening links, stopping this computer's
 * ring, and the developer panel's commands. Phase 3 adds call sound (the phone line over Bluetooth,
 * src-tauri/src/phase3/callaudio.rs), the call window, what closing the window does, the firewall
 * rule, Windows' Bluetooth settings and installing the screen tools from a file. Not part of the contract.
 *
 * Inside the app this is `TauriShell` (Rust commands in src-tauri/src/phase2/commands.rs and
 * src-tauri/src/dev.rs), whichever hub backend runs. In a plain browser it is `BrowserShell`,
 * which does what a browser can (a file input, window.open) and says so where it cannot.
 */
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { HubError, toHubError, type Unsubscribe } from "./contract";
import { fakeDeviceId } from "./mock/ids";

export interface FileDrop {
  type: "enter" | "over" | "drop" | "leave";
  /** Real paths in the app; in a browser, made-up paths from the file names. */
  paths: string[];
  /** CSS pixels in the window, for finding what is under the pointer. */
  x: number;
  y: number;
}

/** A presented notification was clicked: open that device's page on a tab. */
export interface OpenDeviceRequest {
  device_id: string;
  tab: string;
}

export interface DevEvent {
  piece: string;
  message: string;
  time: number;
}

/** A text's notification, or the call window's "Open in AxiHub": open the device's paper there. */
export interface OpenPaperRequest {
  device_id: string;
  paper: "messages" | "calls";
  thread: string | null;
}

/** A phone line Windows can carry calls on (axihub-phoneline's PhoneStatus). */
export interface PhoneLine {
  id: string;
  name: string;
  address: string | null;
  state: "unsupported" | "no_identity" | "access_denied" | "not_registered" | "registered" | "connecting" | "connected" | "error";
  detail: string;
  registered: boolean | null;
  connected: boolean | null;
  audio_routing: "allowed" | "denied" | "unknown" | null;
  last_error: string | null;
}

/** A call on a phone line (axihub-phoneline's LineCall). */
export interface LineCall {
  id: string;
  phone_id: string;
  status: "incoming" | "dialing" | "talking" | "held" | "ended" | "lost";
  direction: "incoming" | "outgoing";
  number: string | null;
  name: string | null;
  /** where the call's sound is */
  audio: "pc" | "phone" | "unknown";
  muted: boolean;
}

/** Call sound on this PC: the phone-line backend, its lines and calls, and the user's choices. */
export interface CallAudioView {
  running: boolean;
  mode: { kind: "fake"; scenario: string } | { kind: "helper"; path: string } | null;
  environment: { capabilities: { route_audio: boolean; answer: boolean; dial: boolean }; problem: string | null } | null;
  /** Why call sound cannot work here (no Bluetooth, no helper, no identity, not on this system). */
  problem: string | null;
  phones: PhoneLine[];
  calls: Record<string, LineCall[]>;
  /** paired device id -> phone line id */
  lines: Record<string, string>;
  /** paired devices whose calls stay on the phone ("Not now") */
  declined: string[];
  busy: string | null;
}

export type CloseAction = "tray" | "quit";

export interface ClipboardSnapshot {
  summary: string | null;
  sensitive: boolean;
  own: boolean;
  skipped: string | null;
  formats: string[];
  sequence: number;
  watching: boolean;
}

export interface ShellApi {
  /** True inside the app: pickers return real paths and drops carry them. */
  readonly native: boolean;
  pickFiles(title?: string): Promise<string[]>;
  pickFolder(start?: string | null, title?: string): Promise<string | null>;
  revealPath(path: string): Promise<void>;
  openFolder(path: string): Promise<void>;
  /** Web links only; anything else is refused. */
  openLink(text: string): Promise<void>;
  defaultReceiveDir(): Promise<string | null>;
  /** Stops this computer's ring sound. */
  stopLocalRing(): Promise<void>;
  onFileDrop(handler: (drop: FileDrop) => void): Promise<Unsubscribe>;
  onOpenDevice(handler: (req: OpenDeviceRequest) => void): Promise<Unsubscribe>;
  onOpenPaper(handler: (req: OpenPaperRequest) => void): Promise<Unsubscribe>;

  // Phase 3.
  /** Call sound: the phone-line backend's state (starts it when it is not running). */
  callAudioState(): Promise<CallAudioView>;
  onCallAudio(handler: (v: CallAudioView) => void): Promise<Unsubscribe>;
  callAudioStart(): Promise<void>;
  /** "Ask Windows": registers AxiHub for the phone line (the user's click only). */
  callAudioSetup(deviceId: string, phoneId: string | null): Promise<void>;
  /** "Not now: answer on the phone". */
  callAudioDecline(deviceId: string): Promise<void>;
  /** "Set up again": releases the phone line. */
  callAudioForget(deviceId: string): Promise<void>;
  openBluetoothSettings(): Promise<void>;
  /** The main window shows this phone's Calls paper (the call window steps aside), or null. */
  callWindowSuppressed(source: string | null): Promise<void>;
  getCloseAction(): Promise<CloseAction | null>;
  setCloseAction(action: CloseAction, closeNow: boolean): Promise<void>;
  /** The main window was closed before the user chose what closing does. */
  onCloseAsked(handler: () => void): Promise<Unsubscribe>;
  /** The rule that lets other devices find this PC through Windows Firewall, as text. Never run. */
  firewallRule(): Promise<string>;
  /** Installs the screen tools from an archive the user picks; false when cancelled. */
  installScreenToolsFromFile(): Promise<boolean>;

  // Developer panel (debug builds of the app).
  devToolsAvailable(): Promise<boolean>;
  onDevEvent(handler: (e: DevEvent) => void): Promise<Unsubscribe>;
  devClipboardWatch(on: boolean): Promise<boolean>;
  devClipboardRead(): Promise<ClipboardSnapshot>;
  devClipboardApplyText(text: string): Promise<void>;
  devClipboardApplyImage(): Promise<void>;
  devNotifyShow(title: string, text: string, withReply: boolean): Promise<string>;
  devNotifyWithdraw(key: string): Promise<void>;
  devRing(on: boolean): Promise<boolean>;
  devLastDrop(): Promise<string[]>;
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    throw toHubError(err, `The app could not run "${command}".`);
  }
}

export class TauriShell implements ShellApi {
  readonly native = true;

  pickFiles(title?: string) {
    return call<string[]>("pick_files", { title: title ?? null });
  }
  pickFolder(start?: string | null, title?: string) {
    return call<string | null>("pick_folder", { title: title ?? "Choose where received files go", start: start ?? null });
  }
  revealPath(path: string) {
    return call<void>("reveal_path", { path });
  }
  openFolder(path: string) {
    return call<void>("open_folder", { path });
  }
  openLink(text: string) {
    return call<void>("open_link", { text });
  }
  defaultReceiveDir() {
    return call<string>("default_receive_dir");
  }
  stopLocalRing() {
    return call<void>("stop_local_ring");
  }
  async onFileDrop(handler: (drop: FileDrop) => void): Promise<Unsubscribe> {
    const { getCurrentWebview } = await import("@tauri-apps/api/webview");
    let lastPaths: string[] = [];
    return getCurrentWebview().onDragDropEvent((event) => {
      const p = event.payload;
      const ratio = window.devicePixelRatio || 1;
      const pos = "position" in p ? { x: p.position.x / ratio, y: p.position.y / ratio } : { x: -1, y: -1 };
      if (p.type === "enter" || p.type === "drop") lastPaths = p.paths;
      handler({ type: p.type, paths: p.type === "leave" ? [] : lastPaths, ...pos });
    });
  }
  onOpenDevice(handler: (req: OpenDeviceRequest) => void) {
    return listen<OpenDeviceRequest>("shell_open_device", (e) => handler(e.payload));
  }
  onOpenPaper(handler: (req: OpenPaperRequest) => void) {
    return listen<OpenPaperRequest>("shell_open_paper", (e) => handler(e.payload));
  }
  callAudioState() {
    return call<CallAudioView>("call_audio_state");
  }
  onCallAudio(handler: (v: CallAudioView) => void) {
    return listen<CallAudioView>("call_audio_changed", (e) => handler(e.payload));
  }
  callAudioStart() {
    return call<void>("call_audio_start");
  }
  async callAudioSetup(deviceId: string, phoneId: string | null) {
    await call<unknown>("call_audio_setup", { device_id: deviceId, phone_id: phoneId });
  }
  callAudioDecline(deviceId: string) {
    return call<void>("call_audio_decline", { device_id: deviceId });
  }
  callAudioForget(deviceId: string) {
    return call<void>("call_audio_forget", { device_id: deviceId });
  }
  openBluetoothSettings() {
    return call<void>("open_bluetooth_settings");
  }
  callWindowSuppressed(source: string | null) {
    return call<void>("callwin_set_suppressed", { source });
  }
  getCloseAction() {
    return call<CloseAction | null>("get_close_action");
  }
  setCloseAction(action: CloseAction, closeNow: boolean) {
    return call<void>("set_close_action", { action, close_now: closeNow });
  }
  onCloseAsked(handler: () => void) {
    return listen("shell_close_asked", () => handler());
  }
  firewallRule() {
    return call<string>("firewall_rule");
  }
  installScreenToolsFromFile() {
    return call<boolean>("screen_install_tools_file");
  }

  devToolsAvailable() {
    return call<boolean>("dev_tools_available").catch(() => false);
  }
  onDevEvent(handler: (e: DevEvent) => void) {
    return listen<DevEvent>("dev_platform_event", (e) => handler(e.payload));
  }
  devClipboardWatch(on: boolean) {
    return call<boolean>("dev_clipboard_watch", { on });
  }
  devClipboardRead() {
    return call<ClipboardSnapshot>("dev_clipboard_read");
  }
  devClipboardApplyText(text: string) {
    return call<void>("dev_clipboard_apply_text", { text });
  }
  devClipboardApplyImage() {
    return call<void>("dev_clipboard_apply_image");
  }
  devNotifyShow(title: string, text: string, withReply: boolean) {
    return call<string>("dev_notify_show", { title, text, with_reply: withReply });
  }
  devNotifyWithdraw(key: string) {
    return call<void>("dev_notify_withdraw", { key });
  }
  devRing(on: boolean) {
    return call<boolean>("dev_ring", { on });
  }
  devLastDrop() {
    return call<string[]>("dev_last_drop");
  }
}

const NOT_IN_BROWSER = "This works in the AxiHub app, not in a browser preview.";

/** A browser has no file paths; the mock only needs names, so these stand in. */
export function browserPath(name: string): string {
  return `C:\\Users\\you\\Documents\\${name}`;
}

export class BrowserShell implements ShellApi {
  readonly native = false;

  pickFiles(): Promise<string[]> {
    return new Promise((resolve) => {
      const input = document.createElement("input");
      input.type = "file";
      input.multiple = true;
      input.addEventListener("change", () => resolve([...(input.files ?? [])].map((f) => browserPath(f.name))));
      input.addEventListener("cancel", () => resolve([]));
      input.click();
    });
  }
  async pickFolder(): Promise<string | null> {
    throw new HubError(NOT_IN_BROWSER);
  }
  async revealPath(): Promise<void> {
    throw new HubError(NOT_IN_BROWSER);
  }
  async openFolder(): Promise<void> {
    throw new HubError(NOT_IN_BROWSER);
  }
  async openLink(text: string): Promise<void> {
    window.open(text, "_blank", "noopener,noreferrer");
  }
  async defaultReceiveDir(): Promise<string | null> {
    return null;
  }
  async stopLocalRing(): Promise<void> {}
  async onFileDrop(handler: (drop: FileDrop) => void): Promise<Unsubscribe> {
    // dragenter/dragleave fire for every child element; count them so "leave" means the window.
    let depth = 0;
    const hasFiles = (e: DragEvent) => !!e.dataTransfer && [...e.dataTransfer.types].includes("Files");
    const onEnter = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      depth += 1;
      if (depth === 1) handler({ type: "enter", paths: [], x: e.clientX, y: e.clientY });
    };
    const onOver = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      handler({ type: "over", paths: [], x: e.clientX, y: e.clientY });
    };
    const onLeave = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      depth = Math.max(0, depth - 1);
      if (depth === 0) handler({ type: "leave", paths: [], x: -1, y: -1 });
    };
    const onDrop = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      depth = 0;
      const paths = [...(e.dataTransfer?.files ?? [])].map((f) => browserPath(f.name));
      handler({ type: "drop", paths, x: e.clientX, y: e.clientY });
    };
    window.addEventListener("dragenter", onEnter);
    window.addEventListener("dragover", onOver);
    window.addEventListener("dragleave", onLeave);
    window.addEventListener("drop", onDrop);
    return () => {
      window.removeEventListener("dragenter", onEnter);
      window.removeEventListener("dragover", onOver);
      window.removeEventListener("dragleave", onLeave);
      window.removeEventListener("drop", onDrop);
    };
  }
  async onOpenDevice(): Promise<Unsubscribe> {
    return () => {};
  }
  async onOpenPaper(): Promise<Unsubscribe> {
    return () => {};
  }

  // Call sound in a browser preview: a simulated phone line (review knob `callAudio`), so every state of the
  // setup card and the call window can be seen. Nothing here touches Bluetooth.
  callAudio: CallAudioView = browserCallAudio("ready");
  private callAudioHandlers = new Set<(v: CallAudioView) => void>();
  private closeAction: CloseAction | null = null;
  setCallAudio(v: CallAudioView) {
    this.callAudio = v;
    for (const h of this.callAudioHandlers) h(v);
  }
  async callAudioState() {
    return this.callAudio;
  }
  async onCallAudio(handler: (v: CallAudioView) => void): Promise<Unsubscribe> {
    this.callAudioHandlers.add(handler);
    return () => this.callAudioHandlers.delete(handler);
  }
  async callAudioStart() {}
  async callAudioSetup(deviceId: string) {
    await new Promise((r) => setTimeout(r, 600));
    this.setCallAudio({ ...browserCallAudio("ready"), lines: { [deviceId]: "fake-pixel" } });
  }
  async callAudioDecline(deviceId: string) {
    this.setCallAudio({ ...this.callAudio, declined: [...this.callAudio.declined, deviceId] });
  }
  async callAudioForget(deviceId: string) {
    const lines = { ...this.callAudio.lines };
    delete lines[deviceId];
    this.setCallAudio({ ...browserCallAudio("setup-2"), lines });
  }
  async openBluetoothSettings() {
    // The preview moves on to the second step after a moment, as the app does when the phone appears.
    window.setTimeout(() => this.setCallAudio(browserCallAudio("setup-2")), 900);
  }
  async callWindowSuppressed() {}
  async getCloseAction() {
    return this.closeAction;
  }
  async setCloseAction(action: CloseAction) {
    this.closeAction = action;
  }
  async onCloseAsked(): Promise<Unsubscribe> {
    return () => {};
  }
  async firewallRule() {
    return 'New-NetFirewallRule -DisplayName "AxiHub" -Direction Inbound -Action Allow -Profile Private -Program "C:\\Program Files\\AxiHub\\AxiHub.exe"';
  }
  installScreenToolsFromFile(): Promise<boolean> {
    return Promise.reject(new HubError(NOT_IN_BROWSER));
  }

  async devToolsAvailable() {
    return false;
  }
  async onDevEvent(): Promise<Unsubscribe> {
    return () => {};
  }
  devClipboardWatch(): Promise<boolean> {
    return Promise.reject(new HubError(NOT_IN_BROWSER));
  }
  devClipboardRead(): Promise<ClipboardSnapshot> {
    return Promise.reject(new HubError(NOT_IN_BROWSER));
  }
  devClipboardApplyText(): Promise<void> {
    return Promise.reject(new HubError(NOT_IN_BROWSER));
  }
  devClipboardApplyImage(): Promise<void> {
    return Promise.reject(new HubError(NOT_IN_BROWSER));
  }
  devNotifyShow(): Promise<string> {
    return Promise.reject(new HubError(NOT_IN_BROWSER));
  }
  devNotifyWithdraw(): Promise<void> {
    return Promise.reject(new HubError(NOT_IN_BROWSER));
  }
  devRing(): Promise<boolean> {
    return Promise.reject(new HubError(NOT_IN_BROWSER));
  }
  devLastDrop(): Promise<string[]> {
    return Promise.reject(new HubError(NOT_IN_BROWSER));
  }
}

/** The browser preview's phone line in each state of the call-sound card (spec/phase3.md 3.5). */
export function browserCallAudio(state: "ready" | "setup-1" | "setup-2" | "none" | "phone"): CallAudioView {
  const phone: PhoneLine = { id: "fake-pixel", name: "Pixel phone", address: "AA:BB:CC:00:11:22", state: state === "ready" ? "connected" : "not_registered", detail: "", registered: state === "ready", connected: state === "ready", audio_routing: "allowed", last_error: null };
  return {
    running: state !== "none",
    mode: { kind: "fake", scenario: state },
    environment: { capabilities: { route_audio: true, answer: true, dial: true }, problem: null },
    problem: state === "none" ? "This PC has no Bluetooth, which Windows needs to carry a call’s sound." : null,
    phones: state === "setup-1" || state === "none" ? [] : [phone],
    calls: {},
    lines: state === "ready" ? { [fakeDeviceId("phone")]: "fake-pixel" } : {},
    declined: state === "phone" ? [fakeDeviceId("phone")] : [],
    busy: null,
  };
}

export function chooseShell(): ShellApi {
  let native: boolean;
  try {
    native = isTauri();
  } catch {
    native = false;
  }
  return native ? new TauriShell() : new BrowserShell();
}
