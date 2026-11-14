/**
 * What the desktop shell itself offers the UI, apart from the core: native file and folder
 * pickers, files dropped on the window, "show in folder", opening links, stopping this computer's
 * ring, and the developer panel's commands. Not part of the contract.
 *
 * Inside the app this is `TauriShell` (Rust commands in src-tauri/src/phase2/commands.rs and
 * src-tauri/src/dev.rs), whichever hub backend runs. In a plain browser it is `BrowserShell`,
 * which does what a browser can (a file input, window.open) and says so where it cannot.
 */
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { HubError, toHubError, type Unsubscribe } from "./contract";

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
  pickFolder(start?: string | null): Promise<string | null>;
  revealPath(path: string): Promise<void>;
  openFolder(path: string): Promise<void>;
  /** Web links only; anything else is refused. */
  openLink(text: string): Promise<void>;
  defaultReceiveDir(): Promise<string | null>;
  /** Stops this computer's ring sound. */
  stopLocalRing(): Promise<void>;
  onFileDrop(handler: (drop: FileDrop) => void): Promise<Unsubscribe>;
  onOpenDevice(handler: (req: OpenDeviceRequest) => void): Promise<Unsubscribe>;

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
  pickFolder(start?: string | null) {
    return call<string | null>("pick_folder", { title: "Choose where received files go", start: start ?? null });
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

export function chooseShell(): ShellApi {
  let native: boolean;
  try {
    native = isTauri();
  } catch {
    native = false;
  }
  return native ? new TauriShell() : new BrowserShell();
}
