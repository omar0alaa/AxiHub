/**
 * Holds the Screen feature's snapshot (Android screens and the clipboard worker), fed by the shell's
 * `screen_changed` events. Like the hub store, every event carries the whole value, so the store
 * replaces rather than merges. Notices (`screen_notice`) go to listeners, which turn them into toasts.
 */
import { errorMessage, type DeviceId } from "../api/contract";
import type { DeviceScreen, ScreenApi, ScreenNotice, ScreenSnapshot } from "../api/screen";

export interface ScreenState {
  snapshot: ScreenSnapshot | null;
  /** Why the snapshot could not be loaded, if it could not. */
  error: string | null;
}

type Listener = () => void;

export class ScreenStore {
  private state: ScreenState = { snapshot: null, error: null };
  private readonly listeners = new Set<Listener>();
  private readonly noticeListeners = new Set<(n: ScreenNotice) => void>();
  private unsubscribers: (() => void)[] = [];

  constructor(readonly api: ScreenApi) {}

  getState = (): ScreenState => this.state;

  subscribe = (listener: Listener): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  onNotice(listener: (n: ScreenNotice) => void): () => void {
    this.noticeListeners.add(listener);
    return () => this.noticeListeners.delete(listener);
  }

  private set(patch: Partial<ScreenState>): void {
    this.state = { ...this.state, ...patch };
    for (const l of [...this.listeners]) l();
  }

  /** Subscribes first, then loads, so no change is missed in between. */
  async start(): Promise<void> {
    this.stop();
    try {
      this.unsubscribers = await Promise.all([
        this.api.onChanged((snapshot) => this.set({ snapshot, error: null })),
        this.api.onNotice((n) => {
          for (const l of [...this.noticeListeners]) l(n);
        }),
      ]);
      const snapshot = await this.api.state();
      // An event may have brought a newer one already; it carries the whole state either way.
      if (!this.state.snapshot) this.set({ snapshot, error: null });
    } catch (err) {
      this.set({ error: errorMessage(err) });
    }
  }

  stop(): void {
    this.unsubscribers.forEach((u) => u());
    this.unsubscribers = [];
  }

  /** Takes a snapshot a command returned. */
  apply(snapshot: ScreenSnapshot): void {
    this.set({ snapshot });
  }

  device(id: DeviceId): DeviceScreen | null {
    return this.state.snapshot?.devices[id] ?? null;
  }
}
