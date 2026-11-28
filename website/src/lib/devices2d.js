// AxiHub website: devices drawn flat, as the app draws them on the desk (design/tabletop/js/devices.js):
// composed from millimetre specs of generic models, scaled so size grows with the square root of real size.
// The glass is a <canvas> painted by faces.js, so the faces match the 3D versions exactly.
import { paintFace } from './faces.js';

export const MODELS = {
  phone: { kind: 'phone', frame: [72, 158], corner: 9, bezel: { l: 2.2, r: 2.2, t: 2.6, b: 2.8 }, screenR: 7.4, punch: { y: 5, d: 3.2 },
    buttons: [{ side: 'r', y: 38, h: 12 }, { side: 'r', y: 56, h: 20 }] },
  tablet: { kind: 'tablet', frame: [248, 172], corner: 10, bezel: { l: 9, r: 9, t: 9, b: 9 }, screenR: 3.5, cam: { y: 4.5, d: 2.4 },
    buttons: [{ side: 't', x: 22, w: 14 }, { side: 't', x: 200, w: 22 }] },
  laptop: { kind: 'laptop', frame: [304, 204], corner: 6, bezel: { l: 6.5, r: 6.5, t: 9, b: 13 }, screenR: 1.5, base: { w: 322, h: 12, top: 4 } },
  pc: { kind: 'pc', frame: [560, 330], corner: 5, bezel: { l: 8, r: 8, t: 8, b: 20 }, screenR: 1, stand: { neck: [40, 96], foot: [210, 10] },
    tower: { w: 160, h: 350, gap: -72 } },
};

function bbox(m) {
  const [fw, fh] = m.frame;
  if (m.kind === 'pc') return { w: fw + m.tower.gap + m.tower.w, h: fh + m.stand.neck[1] * 0.55 + m.stand.foot[1], fx: 0 };
  if (m.kind === 'laptop') return { w: Math.max(fw, m.base.w), h: fh + m.base.h, fx: (Math.max(fw, m.base.w) - fw) / 2 };
  return { w: fw + 2, h: fh + (m.kind === 'tablet' ? 1.2 : 0), fx: 1 };
}

// Size for a given height in px (the sentence sets devices by line height, not by k).
export function measure(kind, heightPx) {
  const m = MODELS[kind], b = bbox(m);
  const s = heightPx / b.h;
  return { m, b, s, w: b.w * s, h: heightPx };
}

const px = (v) => `${Math.round(v * 100) / 100}px`;
function part(cls, x, y, w, h, r, bg) {
  const d = document.createElement('div');
  d.className = 'dv-part ' + cls;
  d.style.cssText = `left:${px(x)};top:${px(y)};width:${px(w)};height:${px(h)};border-radius:${typeof r === 'string' ? r : px(r)};${bg ? `background:${bg};` : ''}`;
  return d;
}

/** Build a device element of `kind` at `heightPx`. Returns { el, body, canvas, paint(face), w, h }. */
export function createDevice(kind, heightPx, opts = {}) {
  const g = measure(kind, heightPx), m = g.m, s = g.s, b = g.b;
  const el = document.createElement(opts.tag || 'span');
  el.className = `dv dv--${kind}`;
  el.style.width = px(g.w); el.style.height = px(g.h);
  const body = document.createElement('span');
  body.className = 'dv-body';
  const [fw, fh] = m.frame;
  const fx = b.fx;
  const top = m.kind === 'tablet' ? 1.2 : 0;
  if (kind === 'pc') {
    const t = m.tower, st = m.stand, footY = b.h - st.foot[1];
    const tx = fw + t.gap, ty = b.h - t.h;
    body.append(
      part('dv-tower', tx * s, ty * s, t.w * s, t.h * s, 3.2 * s, 'var(--carbon)'),
      part('dv-led', (tx + t.w / 2 - 3) * s, (ty + 16) * s, 6 * s, 6 * s, '50%'),
      part('dv-vent', (tx + 22) * s, (ty + t.h - 120) * s, (t.w - 44) * s, 84 * s, 2 * s),
      part('dv-neck', (fw / 2 - st.neck[0] / 2) * s, (fh - 6) * s, st.neck[0] * s, (footY - fh + 6) * s, 2 * s, 'var(--alu)'),
      part('dv-foot', (fw / 2 - st.foot[0] / 2) * s, footY * s, st.foot[0] * s, st.foot[1] * s, `${px(2 * s)} ${px(2 * s)} ${px(5 * s)} ${px(5 * s)}`, 'var(--alu)'),
      part('dv-frame', 0, 0, fw * s, fh * s, m.corner * s, 'var(--carbon)'));
  } else if (kind === 'laptop') {
    const bs = m.base, bx = (b.w - bs.w) / 2, by = b.h - bs.h;
    body.append(
      part('dv-frame', fx * s, 0, fw * s, fh * s, `${px(m.corner * s)} ${px(m.corner * s)} ${px(s)} ${px(s)}`, 'var(--alu)'),
      part('dv-base', bx * s, by * s, bs.w * s, bs.h * s, `${px(1.6 * s)} ${px(1.6 * s)} ${px(5 * s)} ${px(5 * s)}`, 'var(--alu)'));
  } else {
    for (const bt of m.buttons || []) {
      if (bt.side === 'r') body.append(part('dv-btn', (fx + fw - 0.6) * s, bt.y * s, 2 * s, bt.h * s, `0 ${px(s)} ${px(s)} 0`, 'var(--graphite)'));
      if (bt.side === 't') body.append(part('dv-btn', (fx + bt.x) * s, 0, bt.w * s, 2 * s, `${px(s)} ${px(s)} 0 0`, 'var(--graphite)'));
    }
    body.append(part('dv-frame', fx * s, top * s, fw * s, fh * s, m.corner * s, 'var(--graphite)'));
  }
  const sx = (fx + m.bezel.l) * s, sy = (top + m.bezel.t) * s;
  const sw = (fw - m.bezel.l - m.bezel.r) * s, sh = (fh - m.bezel.t - m.bezel.b) * s;
  const screen = part('dv-screen', sx, sy, sw, sh, m.screenR * s);
  const canvas = document.createElement('canvas');
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const cw = opts.canvasPx || sw * dpr;
  canvas.width = Math.round(cw); canvas.height = Math.round(cw * sh / sw);
  screen.append(canvas);
  if (m.punch) screen.append(part('dv-punch', sw / 2 - (m.punch.d * s) / 2, (m.punch.y - m.bezel.t) * s, m.punch.d * s, m.punch.d * s, '50%'));
  body.append(screen);
  const shadow = document.createElement('span');
  shadow.className = 'dv-shadow';
  shadow.style.setProperty('--shw', px(g.w * (kind === 'pc' ? 0.98 : 0.92)));
  shadow.style.setProperty('--shh', px(Math.max(6, Math.min(26, g.w * 0.07))));
  shadow.innerHTML = '<i></i><b></b>';
  el.append(shadow, body);
  const api = {
    el, body, canvas, w: g.w, h: g.h, screen: { x: sx, y: sy, w: sw, h: sh }, face: null,
    paint(face) { api.face = face; paintFace(canvas, face); },
  };
  return api;
}
