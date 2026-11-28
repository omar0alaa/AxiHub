// Where the video sits inside the canvas, and how a pointer position maps to device pixels.

export type Rect = { x: number; y: number; w: number; h: number };
export type Fit = "contain" | "cover";

/** The rectangle the content fills inside a box, keeping its aspect ratio, centred. */
export function fitRect(boxW: number, boxH: number, contentW: number, contentH: number, fit: Fit = "contain"): Rect {
  if (boxW <= 0 || boxH <= 0 || contentW <= 0 || contentH <= 0) return { x: 0, y: 0, w: 0, h: 0 };
  const scale = fit === "contain" ? Math.min(boxW / contentW, boxH / contentH) : Math.max(boxW / contentW, boxH / contentH);
  const w = contentW * scale;
  const h = contentH * scale;
  return { x: (boxW - w) / 2, y: (boxH - h) / 2, w, h };
}

export type FramePoint = { x: number; y: number; inside: boolean };

/**
 * Maps a point in the canvas's CSS pixel space (0,0 = its top-left corner) to video-frame
 * pixels. `inside` says whether it fell on the picture; outside points are clamped to its edge
 * (a drag that leaves the picture keeps moving along the edge, as on a real screen).
 */
export function toFramePoint(px: number, py: number, boxW: number, boxH: number, frameW: number, frameH: number, fit: Fit = "contain"): FramePoint {
  const r = fitRect(boxW, boxH, frameW, frameH, fit);
  if (r.w === 0 || r.h === 0) return { x: 0, y: 0, inside: false };
  const fx = ((px - r.x) / r.w) * frameW;
  const fy = ((py - r.y) / r.h) * frameH;
  const inside = fx >= 0 && fy >= 0 && fx < frameW && fy < frameH;
  return {
    x: Math.min(frameW - 1, Math.max(0, Math.floor(fx))),
    y: Math.min(frameH - 1, Math.max(0, Math.floor(fy))),
    inside,
  };
}

/** Browser wheel deltas to scroll notches (positive = up/right as Android's scroll axes). */
export function wheelToNotches(deltaX: number, deltaY: number, deltaMode: number): { h: number; v: number } {
  // deltaMode: 0 pixels, 1 lines, 2 pages. About 100 px or 3 lines make one notch.
  const per = deltaMode === 1 ? 3 : deltaMode === 2 ? 1 / 3 : 100;
  const clamp = (v: number) => (v === 0 ? 0 : Math.max(-16, Math.min(16, v)));
  return { h: clamp(deltaX / per), v: clamp(-deltaY / per) };
}
