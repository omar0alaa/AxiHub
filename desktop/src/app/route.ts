/** Where the main window is. Devices are the top level; the rest are app views. */
export type Route =
  | { view: "device"; id: string }
  | { view: "add" }
  | { view: "settings" }
  | { view: "logs" }
  /** Platform checks for development (debug builds; not in the rail). */
  | { view: "dev" };

/** The tab id used for this device. Paired devices use their device ID. */
export const SELF_TAB = "self";

export function sameRoute(a: Route, b: Route): boolean {
  if (a.view !== b.view) return false;
  return a.view !== "device" || (b.view === "device" && a.id === b.id);
}

/**
 * Keeps a device route valid: when the device it points at is gone (unpaired),
 * fall back to this device's tab.
 */
export function resolveRoute(route: Route, pairedIds: readonly string[]): Route {
  if (route.view === "device" && route.id !== SELF_TAB && !pairedIds.includes(route.id)) {
    return { view: "device", id: SELF_TAB };
  }
  return route;
}

/** The first screen: the first paired device when there is one, otherwise this device. */
export function initialRoute(pairedIds: readonly string[]): Route {
  return { view: "device", id: pairedIds[0] ?? SELF_TAB };
}
