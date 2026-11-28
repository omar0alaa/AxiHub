import type { PaperId } from "../lib/papers";

/** Where the main window is. The desk is home; a device's page is reached by picking it up. */
export type Route =
  | { view: "home" }
  /**
   * A device's page. `id` is a paired device's id, "self" for this PC, or (debug builds) "adb:<serial>".
   * `paper`: which of its papers lies open (the Overview when left out); `thread` opens a conversation on the
   * Messages paper, with `compose` focusing its field. Switching papers is not a navigation (same key).
   */
  | { view: "device"; id: string; reply?: string; kind?: "phone" | "tablet"; paper?: PaperId; thread?: string; compose?: boolean }
  | { view: "history"; id: string }
  | { view: "pair" }
  | { view: "settings"; sec?: string }
  | { view: "log" }
  | { view: "transfers" }
  | { view: "appmodes"; id: string; from: "device" | "settings" }
  | { view: "errors" }
  /** Platform checks (debug builds). */
  | { view: "dev" };

export type ViewName = Route["view"];

export function routeKey(r: Route): string {
  switch (r.view) {
    case "device":
    case "history":
    case "appmodes":
      return `${r.view}:${r.id}`;
    default:
      return r.view;
  }
}

export function sameRoute(a: Route, b: Route): boolean {
  return routeKey(a) === routeKey(b);
}

/** Where Back (and Escape) goes from a route. */
export function backOf(r: Route): Route {
  switch (r.view) {
    case "history":
      return { view: "device", id: r.id };
    case "appmodes":
      return r.from === "settings" ? { view: "settings", sec: "notif" } : { view: "device", id: r.id };
    default:
      return { view: "home" };
  }
}

/** Keeps a route valid when the device it points at is gone (unpaired). */
export function resolveRoute(r: Route, pairedIds: readonly string[]): Route {
  if ((r.view === "device" || r.view === "history" || r.view === "appmodes") && r.id !== "self" && !r.id.startsWith("adb:") && !pairedIds.includes(r.id)) {
    return { view: "home" };
  }
  return r;
}
