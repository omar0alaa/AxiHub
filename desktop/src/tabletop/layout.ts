/**
 * The desk layout (design/tabletop/DESIGN.md, section 6.2): devices stand on the desk when awake and rest on
 * the wall shelf when asleep; one row, scaled to fit; placards under each object, staggered when they would
 * touch; a notification slip in each device's own column. Below 640 px the desk becomes shelves (one device
 * per row), which the view draws without this function.
 */
import { measure, type Drawable } from "./models";

/** What the desk lays out: something drawable with a name for its placard. */
export type Named = Drawable & { name: string };

/** The empty footprint where a new device will stand, in square-root-mm units (x k = px). */
export const FOOTPRINT = { w: 7.2, h: 2.1 } as const;
/** Gap between objects, in the same units. */
const GAP_K = 1.7;

export interface DeskItem<T extends Named = Named> {
  device?: T;
  /** Asleep: rests on the wall shelf. */
  shelf?: boolean;
  /** The footprint for adding a device. */
  add?: boolean;
}

export interface Slot<T extends Named = Named> {
  item: DeskItem<T>;
  x: number;
  y: number;
  w: number;
  h: number;
  k: number;
  row: "desk" | "shelf";
  /** Placard width allowed (px). */
  pw: number;
  /** 0, or 1 when the placard steps down a row to clear its neighbour. */
  plateRow: number;
}

export interface DeskLayout<T extends Named = Named> {
  mode: "desk" | "shelves";
  k: number;
  ks: number;
  slots: Slot<T>[];
  /** The desk's back edge (px from the scene's top). */
  horizon: number;
  /** Where shelf objects stand, or null without a shelf. */
  shelfY: number | null;
  margin: number;
}

export interface LayoutOptions {
  /** Height of the placard under each object. */
  plateH?: number;
  /** Room under the placards for a notification slip (96 when a device on the desk has one, else 30). */
  slipH?: number;
  minPhone?: number;
  maxPhone?: number;
  /** Measures a placard's text (px) for staggering; defaults to an estimate. */
  textWidth?: (text: string, size: number) => number;
}

const estimate = (t: string, size: number) => t.length * size * 0.55;

export function deskLayout<T extends Named>(W: number, H: number, items: DeskItem<T>[], opts: LayoutOptions = {}): DeskLayout<T> {
  if (W < 640) return { mode: "shelves", k: 0, ks: 0, slots: [], horizon: 0, shelfY: null, margin: 16 };
  const margin = Math.max(28, Math.min(80, W * 0.05));
  const plate = opts.plateH ?? 70;
  const minPhone = opts.minPhone ?? 140;
  const maxPhone = opts.maxPhone ?? Math.min(300, H * 0.42);
  const hasAdd = items.some((i) => i.add);
  const sizeAt = (d: T, k: number) => measure(d, k);
  const rowWidth = (list: T[], k: number, withAdd: boolean) =>
    list.reduce((a, d) => a + sizeAt(d, k).w, 0) + (list.length - 1 + (withAdd ? 1 : 0)) * GAP_K * k + (withAdd ? FOOTPRINT.w * k : 0);
  const rowHeight = (list: T[], k: number) => (list.length ? Math.max(...list.map((d) => sizeAt(d, k).h)) : FOOTPRINT.h * k);
  // A 6.7" phone at scale k (the reference for "a phone is never taller than ...").
  const phoneH = (k: number) => (k * 163.3) / Math.sqrt(Math.hypot(77.3, 163.3));
  const fit = (list: T[], availW: number, availH: number) => {
    const kW = availW / Math.max(1e-6, rowWidth(list, 1, hasAdd));
    const kH = availH / Math.max(1e-6, rowHeight(list, 1));
    return Math.max(2, Math.min(kW, kH, maxPhone / phoneH(1)));
  };

  let front = items.filter((i) => i.device && !i.shelf).map((i) => i.device!);
  let shelf = items.filter((i) => i.device && i.shelf).map((i) => i.device!);
  // If every device but this PC is asleep, they still rest on the shelf; with nothing awake at all, the
  // asleep ones stand on the desk rather than leave it empty.
  if (!front.length) {
    front = shelf;
    shelf = [];
  }
  let k = fit(front, W - margin * 2, H * (shelf.length ? 0.46 : 0.56));
  while (phoneH(k) < minPhone && front.length > 3) {
    // Still too small: the least recent awake device (last in order, never this PC) joins the shelf.
    shelf.unshift(front.pop()!);
    k = fit(front, W - margin * 2, H * 0.42);
  }
  let ks = 0;
  if (shelf.length) {
    const natural = shelf.reduce((a, d) => a + sizeAt(d, 1).w, 0) + (shelf.length - 1) * GAP_K * 1.4;
    ks = Math.min(k * 0.72, (W - margin * 2) / natural);
  }

  const frontH = rowHeight(front, k);
  const shelfH = shelf.length ? rowHeight(shelf, ks) : 0;
  const shelfPlate = shelf.length ? 48 : 0;
  const deskDepth = plate + Math.max(28, H * 0.06) + (opts.slipH ?? 30);
  const contentH = (shelf.length ? shelfH + shelfPlate + 28 : 0) + frontH + deskDepth;
  const topPad = Math.max(8, (H - contentH) * (shelf.length ? 0.45 : 0.42));
  const shelfBase = topPad + shelfH;
  // Objects stand a little in front of the desk's back edge.
  const inset = Math.max(14, Math.min(30, H * 0.035));
  const horizon = (shelf.length ? shelfBase + shelfPlate + 28 : topPad) + frontH - inset;
  const baseY = horizon + inset;

  const slots: Slot<T>[] = [];
  const place = (list: T[], kk: number, y0: number, row: "desk" | "shelf", withAdd: boolean) => {
    const gap = GAP_K * kk * (row === "shelf" ? 1.4 : 1);
    const total = list.reduce((a, d) => a + sizeAt(d, kk).w, 0) + (list.length - 1 + (withAdd ? 1 : 0)) * gap + (withAdd ? FOOTPRINT.w * kk : 0);
    let x = (W - total) / 2;
    for (const d of list) {
      const g = sizeAt(d, kk);
      slots.push({ item: { device: d, shelf: row === "shelf" }, x, y: y0 - g.h, w: g.w, h: g.h, k: kk, row, pw: 240, plateRow: 0 });
      x += g.w + gap;
    }
    if (withAdd) slots.push({ item: { add: true }, x, y: y0 - FOOTPRINT.h * kk * 0.5, w: FOOTPRINT.w * kk, h: FOOTPRINT.h * kk, k: kk, row, pw: 240, plateRow: 0 });
  };
  if (shelf.length) place(shelf, ks, shelfBase, "shelf", false);
  place(front, k, baseY, "desk", hasAdd);
  placePlates(slots, opts.textWidth ?? estimate);
  return { mode: "desk", k, ks, slots, horizon, shelfY: shelf.length ? shelfBase : null, margin };
}

/** Name placards: each centred under its object; when two would touch, every other one steps down a row. */
function placePlates<T extends Named>(slots: Slot<T>[], textWidth: (t: string, size: number) => number) {
  for (const row of ["desk", "shelf"] as const) {
    const list = slots.filter((s) => s.row === row).sort((a, b) => a.x - b.x);
    const onShelf = row === "shelf";
    const lastEnd = [-1e9, -1e9];
    for (const sl of list) {
      const cx = sl.x + sl.w / 2;
      const name = sl.item.add ? "Add a device" : (sl.item.device?.name ?? "");
      const want = Math.min(onShelf ? 200 : 280, Math.max(textWidth(name, onShelf ? 15 : 19), onShelf ? 80 : 96) + 8);
      let r = 0;
      if (cx - want / 2 < lastEnd[0]! + 12) r = cx - want / 2 >= lastEnd[1]! + 12 ? 1 : 0;
      let pw = want;
      if (r === 0 && cx - want / 2 < lastEnd[0]! + 12) pw = Math.max(80, (cx - lastEnd[0]! - 12) * 2);
      sl.pw = pw;
      sl.plateRow = r;
      lastEnd[r] = cx + pw / 2;
    }
  }
}

export type SlipForm = "full" | "compact" | "chip";

export interface SlipPlace {
  form: SlipForm;
  /** Left edge (or the centre, for a chip) and top, in scene px. */
  x: number;
  top: number;
  width: number;
  /** Where the notch points at the device, from the slip's left edge (px); the middle unless it had to move. */
  notch: number;
}

/**
 * Where a device's notification slip lies: under its placard, in its own column. A neighbour that has a slip
 * of its own (or hover actions that drop below its placard) gets half the way between the two; a neighbour
 * that has neither (this PC, the footprint) leaves the slip room up to `clearOf(neighbour)` px from its
 * centre, and the slip moves sideways to use it, its notch still pointing at the device. By default every
 * neighbour shares half the way.
 */
export function slipPlace<T extends Named>(slot: Slot<T>, layout: DeskLayout<T>, sceneH: number, clearOf: (s: Slot<T>) => number | null = () => null, sceneW?: number): SlipPlace | null {
  const all = layout.slots.filter((s) => s.row === "desk").sort((a, b) => a.x - b.x);
  const cx = slot.x + slot.w / 2;
  const i = all.indexOf(slot);
  const prev = all[i - 1];
  const next = all[i + 1];
  const room = (o: Slot<T> | undefined, edge: number) => {
    if (!o) return Math.min(200, edge);
    const d = Math.abs(o.x + o.w / 2 - cx);
    const clear = clearOf(o);
    return clear === null ? d / 2 - 10 : d - clear;
  };
  const left = Math.max(0, room(prev, cx - 12));
  const right = Math.max(0, room(next, (sceneW ?? Infinity) - cx - 12));
  const top = slot.y + slot.h + 16 + 52 + slot.plateRow * 50;
  // Centred if it fits; otherwise as wide as the two sides allow, moved towards the roomier one.
  const total = Math.min(300, left + right);
  const half = Math.min(left, right);
  const w = Math.min(300, Math.max(half * 2, total));
  // The widest form the room allows, then the tallest that fits under it: a full slip needs 120 px of
  // height, a compact one 52, a chip 36.
  const space = sceneH - top - 16;
  const form: SlipForm = w >= 236 && space >= 120 ? "full" : w >= 150 && space >= 52 ? "compact" : "chip";
  if (space < 36) return null;
  if (form === "chip") return { form, x: cx, top, width: 0, notch: 0 };
  const width = Math.max(w, form === "compact" ? 150 : 236);
  // The notch keeps at least 24 px from either end.
  const x = Math.min(Math.max(cx - width / 2, cx - left), cx + right - width);
  const notch = Math.min(Math.max(cx - x, 24), width - 24);
  return { form, x, top, width, notch };
}
