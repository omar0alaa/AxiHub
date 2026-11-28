/**
 * The device-drawing system (design/tabletop/DESIGN.md, section 3): every device is composed from a model
 * spec measured in millimetres from the real product, drawn at the desk's scale, where size grows with the
 * square root of real size:
 *
 *   pxPerMm = k / sqrt(diagonalMm)        (k: the desk's scale, chosen by the layout)
 *
 * so a phone stays a phone next to a monitor without the monitor dwarfing it. Unknown models get their
 * kind's generic drawing, never a placeholder.
 */
import type { DeviceType } from "../api/contract";

export type Kind = DeviceType;

export interface ButtonSpec {
  side: "l" | "r" | "t";
  /** along the side: y for l/r, x for t (mm) */
  at: number;
  /** length along the side (mm) */
  len: number;
  slider?: boolean;
}

export interface ModelSpec {
  id: string;
  kind: Kind;
  name: string;
  frame: [number, number];
  corner: number;
  bezel: { l: number; r: number; t: number; b: number };
  screenR: number;
  punch?: { y: number; d: number };
  cam?: { y: number; d: number };
  buttons?: ButtonSpec[];
  body: string;
  baseBody?: string;
  commbar?: { w: number; h: number };
  base?: { w: number; h: number; top: number };
  trackpoint?: boolean;
  logo?: boolean;
  stand?: { neck: [number, number]; foot: [number, number] };
  tower?: { w: number; h: number; gap: number };
  /** Back of the device, for illustrations (the camera island). */
  back?: { island: { x: number; y: number; r: number } };
}

export const MODELS: Record<string, ModelSpec> = {
  // OnePlus Ace 3 (sold as OnePlus 12R): flat 6.78" display, centred punch-hole, the alert slider on the left.
  "oneplus-ace-3": {
    id: "oneplus-ace-3",
    kind: "phone",
    name: "OnePlus Ace 3",
    frame: [75.3, 163.3],
    corner: 9.6,
    bezel: { l: 1.9, r: 1.9, t: 2.1, b: 2.5 },
    screenR: 8.2,
    punch: { y: 4.4, d: 3.1 },
    buttons: [
      { side: "l", at: 30, len: 9, slider: true },
      { side: "r", at: 44, len: 10 },
      { side: "r", at: 60, len: 22 },
    ],
    body: "--graphite",
    back: { island: { x: 21, y: 21, r: 17 } },
  },
  "generic-phone": {
    id: "generic-phone",
    kind: "phone",
    name: "Phone",
    frame: [72, 158],
    corner: 9,
    bezel: { l: 2.2, r: 2.2, t: 2.6, b: 2.8 },
    screenR: 7.4,
    punch: { y: 5, d: 3.2 },
    buttons: [
      { side: "r", at: 38, len: 12 },
      { side: "r", at: 56, len: 20 },
    ],
    body: "--graphite",
  },
  // Huawei MatePad 11.5 S: even bezels, front camera centred on the long top edge, two buttons on top.
  "matepad-11-5-s": {
    id: "matepad-11-5-s",
    kind: "tablet",
    name: "MatePad 11.5 S",
    frame: [255.9, 176.6],
    corner: 11,
    bezel: { l: 7.6, r: 7.6, t: 7.6, b: 7.6 },
    screenR: 4.2,
    cam: { y: 3.8, d: 2.4 },
    buttons: [
      { side: "t", at: 22, len: 14 },
      { side: "t", at: 210, len: 22 },
    ],
    body: "--graphite",
  },
  "generic-tablet": {
    id: "generic-tablet",
    kind: "tablet",
    name: "Tablet",
    frame: [248, 172],
    corner: 10,
    bezel: { l: 9, r: 9, t: 9, b: 9 },
    screenR: 3.5,
    cam: { y: 4.5, d: 2.4 },
    buttons: [],
    body: "--graphite",
  },
  // ThinkPad X1 Carbon, 14" 16:10: black carbon lid and base, the raised camera bar, a red TrackPoint.
  "thinkpad-x1": {
    id: "thinkpad-x1",
    kind: "laptop",
    name: "ThinkPad X1 Carbon",
    frame: [312.8, 214],
    corner: 4.5,
    bezel: { l: 5.6, r: 5.6, t: 9.5, b: 15.5 },
    screenR: 1.2,
    cam: { y: 4.6, d: 2.2 },
    commbar: { w: 64, h: 3.6 },
    base: { w: 326, h: 13, top: 4.2 },
    trackpoint: true,
    logo: true,
    body: "--carbon",
    baseBody: "--carbon",
  },
  "generic-laptop": {
    id: "generic-laptop",
    kind: "laptop",
    name: "Laptop",
    frame: [304, 204],
    corner: 6,
    bezel: { l: 6.5, r: 6.5, t: 9, b: 13 },
    screenR: 1.5,
    cam: { y: 4.4, d: 2 },
    base: { w: 322, h: 12, top: 4 },
    body: "--alu",
    baseBody: "--alu",
  },
  // A desktop PC: a 27" monitor on a stand, and the tower beside it (what makes it read as "a PC").
  "desktop-tower": {
    id: "desktop-tower",
    kind: "desktop",
    name: "Desktop PC",
    frame: [612, 362],
    corner: 5,
    bezel: { l: 7, r: 7, t: 7, b: 19 },
    screenR: 1,
    stand: { neck: [44, 104], foot: [230, 11] },
    tower: { w: 172, h: 372, gap: -78 },
    body: "--carbon",
  },
  "generic-desktop": {
    id: "generic-desktop",
    kind: "desktop",
    name: "Desktop PC",
    frame: [560, 330],
    corner: 5,
    bezel: { l: 8, r: 8, t: 8, b: 20 },
    screenR: 1,
    stand: { neck: [40, 96], foot: [210, 10] },
    tower: { w: 160, h: 350, gap: -72 },
    body: "--carbon",
  },
};

const GENERIC: Record<Kind, string> = { phone: "generic-phone", tablet: "generic-tablet", laptop: "generic-laptop", desktop: "generic-desktop" };

/**
 * Model names a device reports, mapped to drawings: one table (DESIGN.md 3.4). The core has no model field
 * yet; for Android devices the shell's adb facts carry `ro.product.model` (and the manufacturer).
 * Matched case-insensitively against "<manufacturer> <model>" and the model alone.
 */
const MODEL_NAMES: { pattern: RegExp; model: string }[] = [
  // OnePlus Ace 3 (China) and OnePlus 12R (global): PJE110, CPH2609, CPH2611, CPH2645.
  { pattern: /\b(pje110|cph2609|cph2611|cph2645|oneplus ace 3|oneplus 12r)\b/i, model: "oneplus-ace-3" },
  // Huawei MatePad 11.5 S: SLG-W09, SLG-W19, SLG-AL00 (and the marketing name).
  { pattern: /\b(slg[-_ ]?[a-z]{1,2}\d{2}|matepad 11\.5 ?s)\b/i, model: "matepad-11-5-s" },
  { pattern: /thinkpad x1 carbon|\b21h[mn]\w*\b/i, model: "thinkpad-x1" },
];

/** The drawing for a model string (a code or a marketing name), or null when it is not a known one. */
export function modelIdFor(text: string | null | undefined): string | null {
  if (!text) return null;
  for (const m of MODEL_NAMES) if (m.pattern.test(text)) return m.model;
  return null;
}

export interface Drawable {
  kind: Kind;
  /** A key of MODELS, or null for the kind's generic drawing. */
  model: string | null;
}

export function modelOf(d: Drawable): ModelSpec {
  const known = d.model ? MODELS[d.model] : undefined;
  if (known && known.kind === d.kind) return known;
  return MODELS[GENERIC[d.kind]]!;
}

/** The object's bounding box in mm, including stand, tower, base and buttons. `fx`: the frame's x offset. */
export function bbox(m: ModelSpec): { w: number; h: number; fx: number } {
  const [fw, fh] = m.frame;
  if (m.kind === "desktop" && m.tower && m.stand) return { w: fw + m.tower.gap + m.tower.w, h: fh + m.stand.neck[1] * 0.55 + m.stand.foot[1], fx: 0 };
  if (m.kind === "laptop" && m.base) {
    const w = Math.max(fw, m.base.w);
    return { w, h: fh + m.base.h + (m.commbar ? m.commbar.h : 0), fx: (w - fw) / 2 };
  }
  return { w: fw + 2, h: fh + (m.kind === "tablet" ? 1.2 : 0), fx: 1 };
}

/** The extra mm above the frame: a laptop's camera bar, a tablet's top-edge buttons. */
export function topOffset(m: ModelSpec): number {
  if (m.kind === "laptop" && m.commbar) return m.commbar.h;
  return m.kind === "tablet" ? 1.2 : 0;
}

export interface Geometry {
  m: ModelSpec;
  /** px per mm */
  s: number;
  w: number;
  h: number;
  screen: { x: number; y: number; w: number; h: number; r: number };
}

export function measure(d: Drawable, k: number): Geometry {
  const m = modelOf(d);
  const b = bbox(m);
  const s = k / Math.sqrt(Math.hypot(b.w, b.h));
  const top = topOffset(m);
  return {
    m,
    s,
    w: b.w * s,
    h: b.h * s,
    screen: {
      x: (b.fx + m.bezel.l) * s,
      y: (top + m.bezel.t) * s,
      w: (m.frame[0] - m.bezel.l - m.bezel.r) * s,
      h: (m.frame[1] - m.bezel.t - m.bezel.b) * s,
      r: m.screenR * s,
    },
  };
}

/** The scale at which a device fits a box. */
export function fitK(d: Drawable, w: number, h: number): number {
  const g = measure(d, 1);
  return Math.max(0.1, Math.min(w / g.w, h / g.h));
}

export type Density = "xs" | "s" | "m" | "l";

/** The face's density from the glass size (DESIGN.md 4.2). */
export function density(w: number, h: number): { d: Density; portrait: boolean } {
  const portrait = h > w * 1.15;
  const v = portrait ? w : h;
  const steps = portrait ? [64, 150, 300] : [70, 120, 230];
  const d: Density = v < steps[0]! ? "xs" : v < steps[1]! ? "s" : v < steps[2]! ? "m" : "l";
  return { d, portrait };
}

/** Contact and ambient shadow size for an object of this width (DESIGN.md 3.5). */
export function shadowSize(g: Geometry): { w: number; h: number } {
  const w = g.w * (g.m.kind === "desktop" ? 0.98 : 0.92);
  return { w, h: Math.max(6, Math.min(26, w * 0.07)) };
}
