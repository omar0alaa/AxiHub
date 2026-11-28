// AxiHub website: the app's real screens, recreated on a 2D canvas.
// Used as textures on the 3D monitor, phone and tablet glass, and on flat <canvas> elements in the non-3D
// version. Layouts, tokens, words and states follow design/tabletop/DESIGN.md and spec/phase3.md; content is
// synthetic (Study PC, Phone, Tablet; Maya Okafor and friends; 555-01xx numbers).
//
//   paintScreen(canvas, id, state, theme) -> { slot?: {x, y, w, h} }   (slot in canvas pixels)
//
// No gradients anywhere: flat colours only. The one physical exception, as in the app, is the radial falloff of
// a shadow under an object standing on the desk, and the soft drop shadow under floating cards (shadowBlur).
import { paintFace } from './faces.js';

export const SIZES = { pc: [1024, 576], phone: [360, 785], tablet: [960, 646] };

// ------------------------------------------------------------------ tokens (design/tabletop/css/tokens.css)
const TOKENS = {
  light: {
    wall: '#EDECE8', desk: '#E0DED8', deskEdge: '#D2CFC8', deskLip: '#F7F6F2',
    paper: '#FFFFFF', paper2: '#F6F5F2', paper3: '#EDEBE7', line: '#E4E2DD',
    ink: '#161615', ink2: '#57564F', ink3: '#737168', inkInv: '#FFFFFF',
    accent: '#2F5BFF', accentInk: '#2448D8', onAccent: '#FFFFFF', accentSoft: '#E3E9FF',
    live: '#18915A', danger: '#C8321F', dangerSoft: '#FBE4E0', onDanger: '#FFFFFF',
    graphite: '#2A2B2E', graphiteHi: '#4A4C51', carbon: '#1D1D1F', alu: '#C9CBCE', aluHi: '#E4E5E7',
    contact: 'rgba(28,26,22,0.30)', ambient: 'rgba(28,26,22,0.14)', pop: 'rgba(20,18,14,0.22)', rim: 'rgba(255,255,255,0)',
  },
  dark: {
    wall: '#111112', desk: '#1D1D1F', deskEdge: '#161617', deskLip: '#2E2E31',
    paper: '#252528', paper2: '#2D2D30', paper3: '#37373A', line: '#343437',
    ink: '#F1F0EC', ink2: '#B0AEA7', ink3: '#9C9A93', inkInv: '#111112',
    accent: '#7D97FF', accentInk: '#9AAEFF', onAccent: '#0D0E12', accentSoft: '#232A44',
    live: '#3FC27E', danger: '#FF7A66', dangerSoft: '#3A1F1B', onDanger: '#1A0D0B',
    graphite: '#34363A', graphiteHi: '#5A5D63', carbon: '#2A2A2D', alu: '#6E7176', aluHi: '#8E9196',
    contact: 'rgba(0,0,0,0.62)', ambient: 'rgba(0,0,0,0.36)', pop: 'rgba(0,0,0,0.7)', rim: 'rgba(255,255,255,0.16)',
  },
};
const FONT = '"Bricolage Grotesque", "Segoe UI", Roboto, system-ui, sans-serif';

// ------------------------------------------------------------------ icons: the app's set, 24 grid, round strokes
const circ = (cx, cy, r) => `M${cx - r} ${cy}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`;
const rect = (x, y, w, h, r) => `M${x + r} ${y}h${w - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${h - 2 * r}a${r} ${r} 0 0 1 ${-r} ${r}h${-(w - 2 * r)}a${r} ${r} 0 0 1 ${-r} ${-r}v${-(h - 2 * r)}a${r} ${r} 0 0 1 ${r} ${-r}z`;
const IC = {
  hub: { s: 'M12 4.6 19.4 12 12 19.4 4.6 12z' + circ(4.6, 12, 2.4), f: circ(12, 4.6, 2.4) + circ(19.4, 12, 2.4) + circ(12, 19.4, 2.4) },
  hubFull: { s: 'M12 4.6 19.4 12 12 19.4 4.6 12z', f: circ(12, 4.6, 2.3) + circ(19.4, 12, 2.3) + circ(12, 19.4, 2.3) + circ(4.6, 12, 2.3) },
  back: { s: 'm14.5 5.5-6.5 6.5 6.5 6.5' },
  arrowLeft: { s: 'M19 12H5M11 6l-6 6 6 6' },
  chev: { s: 'm9.5 5.5 6.5 6.5-6.5 6.5' },
  plus: { s: 'M12 5v14M5 12h14' },
  gear: { s: circ(12, 12, 3) + 'M19.4 13.5a7.6 7.6 0 0 0 0-3l2-1.6-2-3.4-2.4 1a7.5 7.5 0 0 0-2.6-1.5L14 2.5h-4l-.4 2.5A7.5 7.5 0 0 0 7 6.5l-2.4-1-2 3.4 2 1.6a7.6 7.6 0 0 0 0 3l-2 1.6 2 3.4 2.4-1a7.5 7.5 0 0 0 2.6 1.5l.4 2.5h4l.4-2.5a7.5 7.5 0 0 0 2.6-1.5l2.4 1 2-3.4z' },
  log: { s: 'M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01' },
  xfer: { s: 'M7 4v13M3.5 13.5 7 17l3.5-3.5M17 20V7M13.5 10.5 17 7l3.5 3.5' },
  x: { s: 'M6 6l12 12M18 6 6 18' },
  reply: { s: 'M9.5 6 4 11.5 9.5 17M4.5 11.5H14a6 6 0 0 1 6 6v1' },
  copy: { s: rect(8, 8, 12, 12, 2.5) + 'M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2' },
  upload: { s: 'M12 16V4M7 8.5l5-5 5 5M5 20h14' },
  send: { s: 'M4.5 12 20 4.5 15.5 20l-3.2-6.3zm7.8 1.7 7.7-9.2' },
  bell: { s: 'M6 16v-5a6 6 0 0 1 12 0v5l1.5 2h-15zM10 20.5a2 2 0 0 0 4 0' },
  bellOff: { s: 'M3 3l18 18M8.5 5.2A6 6 0 0 1 18 11v4M6 9.5V16l-1.5 2h12M10 20.5a2 2 0 0 0 4 0' },
  screen: { s: rect(3, 4.5, 18, 12, 2) + 'M8.5 20h7M12 16.5V20' },
  popout: { s: 'M14 4h6v6M20 4l-8.5 8.5M18 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4' },
  vol: { s: 'M4 9.5h3.5L12 5.5v13l-4.5-4H4zM15.5 9a4.5 4.5 0 0 1 0 6M18 6.5a8 8 0 0 1 0 11' },
  voldown: { s: 'M4 9.5h3.5L12 5.5v13l-4.5-4H4zM16 12h5' },
  volup: { s: 'M4 9.5h3.5L12 5.5v13l-4.5-4H4zM16 12h5M18.5 9.5v5' },
  eyeoff: { s: 'M3 3l18 18M10.6 5.1A10 10 0 0 1 12 5c5 0 8.5 4.3 9.5 7a13 13 0 0 1-2.6 3.8M6.4 6.5A13 13 0 0 0 2.5 12c1 2.7 4.5 7 9.5 7a9.7 9.7 0 0 0 4.4-1M9.9 9.9a3 3 0 0 0 4.2 4.2' },
  eye: { s: 'M2.5 12C3.5 9.3 7 5 12 5s8.5 4.3 9.5 7c-1 2.7-4.5 7-9.5 7s-8.5-4.3-9.5-7z' + circ(12, 12, 3) },
  touch: { s: 'M9 11V5.5a1.5 1.5 0 0 1 3 0V11m0-1.5a1.5 1.5 0 0 1 3 0V11m0-.5a1.5 1.5 0 0 1 3 0V15a6 6 0 0 1-6 6h-.5a6 6 0 0 1-5-2.7L4.3 15a1.6 1.6 0 0 1 2.6-1.8L9 15' },
  mouse: { s: rect(6, 3, 12, 18, 6) + 'M12 7v3.5' },
  navback: { s: 'M16.5 5.5v13L6 12z' },
  navhome: { s: circ(12, 12, 6.5) },
  navrec: { s: rect(6, 6, 12, 12, 2) },
  search: { s: circ(11, 11, 6.5) + 'M20 20l-4.4-4.4' },
  check: { s: 'm5 12.5 4.5 4.5L19 7.5' },
  clock: { s: circ(12, 12, 8.5) + 'M12 7.5V12l3 2' },
  wifi: { s: 'M2 8.8a15 15 0 0 1 20 0M5.2 12.3a10.5 10.5 0 0 1 13.6 0M8.5 15.7a6 6 0 0 1 7 0', f: circ(12, 19.2, 1.2) },
  link: { s: 'M10 14a4.5 4.5 0 0 0 6.4 0l3-3a4.5 4.5 0 0 0-6.4-6.4l-1 1M14 10a4.5 4.5 0 0 0-6.4 0l-3 3a4.5 4.5 0 0 0 6.4 6.4l1-1' },
  down: { s: 'M12 4v12M7 11l5 5 5-5M5 20h14' },
  folder: { s: 'M3.5 7.5a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z' },
  hist: { s: 'M4 12a8 8 0 1 0 2.4-5.7M4 4v3.5h3.5M12 8v4l3 2' },
  bolt: { f: 'M13 2 5 13h6l-1 9 8-11h-6z' },
  image: { s: rect(3.5, 4.5, 17, 15, 2.5) + circ(9, 10, 1.8) + 'M20 16l-4.5-4.5L8 19' },
  phone: { s: rect(7, 2.5, 10, 19, 2.5) + 'M11 18.5h2' },
  call: { s: 'M5 4.5h3.2l1.6 4-2 1.3a10 10 0 0 0 4.4 4.4l1.3-2 4 1.6V17a2 2 0 0 1-2 2A14.5 14.5 0 0 1 3 6.5a2 2 0 0 1 2-2z' },
  hangup: { s: 'M3.2 13.8c4.7-4.3 12.9-4.3 17.6 0l-1.9 2.6-3.4-1.4v-2.3a10 10 0 0 0-7 0V15l-3.4 1.4z' },
  mic: { s: rect(9, 3, 6, 11, 3) + 'M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21' },
  msg: { s: 'M4.5 5.5h15a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H10l-4.5 3.5V16.5h-1a1 1 0 0 1-1-1v-9a1 1 0 0 1 1-1z' },
  pencil: { s: 'M4 20l1-4.5L15.5 5a2.1 2.1 0 0 1 3 3L8 18.5zM13.5 7l3 3' },
  sim: { s: 'M7 3h7l4 4v12a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z' + rect(8.5, 11, 7, 6.5, 1) },
  prev: { s: 'M6 5v14', f: 'M19 5.5v13L8.5 12z' },
  next: { s: 'M18 5v14', f: 'M5 5.5v13L15.5 12z' },
  play: { f: 'M7 4.5v15L19.5 12z' },
  pause: { s: 'M9 5.5v13M15 5.5v13' },
  sort: { s: 'M7 4v16M3.5 16.5 7 20l3.5-3.5M13 6h8M13 11h6M13 16h4' },
  grid: { s: rect(4, 4, 6.5, 6.5, 1.5) + rect(13.5, 4, 6.5, 6.5, 1.5) + rect(4, 13.5, 6.5, 6.5, 1.5) + rect(13.5, 13.5, 6.5, 6.5, 1.5) },
  listv: { s: 'M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01' },
  person: { s: circ(12, 8.5, 3.8) + 'M4.5 20a7.5 7.5 0 0 1 15 0' },
  moon: { s: 'M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z' },
  camera: { s: 'M4 8h3l1.8-2.5h6.4L17 8h3a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9a1 1 0 0 1 1-1z' + circ(12, 13, 3.5) },
  note: { s: 'M9 18V6l10-2v12' + circ(6.5, 18, 2.5) + circ(16.5, 16, 2.5) },
  notes: { s: rect(5, 3.5, 14, 17, 2.5) + 'M8.5 8h7M8.5 12h7M8.5 16h4' },
  settingsG: { s: circ(12, 12, 3) + 'M12 2.8v3M12 18.2v3M2.8 12h3M18.2 12h3M5.5 5.5l2.1 2.1M16.4 16.4l2.1 2.1M5.5 18.5l2.1-2.1M16.4 7.6l2.1-2.1' },
  signal: { f: 'M3 18h2.6v3H3zM8 14.5h2.6V21H8zM13 11h2.6v10H13zM18 7h2.6v14H18z' },
};
const P2D = new Map();
function icon(ctx, name, x, y, size, color, lw = 1.75) {
  const ic = IC[name];
  if (!ic) return;
  let p = P2D.get(name);
  if (!p) { p = { s: ic.s ? new Path2D(ic.s) : null, f: ic.f ? new Path2D(ic.f) : null }; P2D.set(name, p); }
  ctx.save();
  ctx.translate(x, y);
  ctx.scale(size / 24, size / 24);
  ctx.strokeStyle = color; ctx.fillStyle = color;
  ctx.lineWidth = lw; ctx.lineCap = 'round'; ctx.lineJoin = 'round';
  if (p.s) ctx.stroke(p.s);
  if (p.f) ctx.fill(p.f);
  ctx.restore();
}

// ------------------------------------------------------------------ drawing kit
const font = (ctx, w, px) => { ctx.font = `${w} ${px}px ${FONT}`; };
function rr(ctx, x, y, w, h, r) { ctx.beginPath(); ctx.roundRect(x, y, w, h, r); }
function fillRR(ctx, x, y, w, h, r, color) { ctx.fillStyle = color; rr(ctx, x, y, w, h, r); ctx.fill(); }
function strokeRR(ctx, x, y, w, h, r, color, lw = 1) { ctx.strokeStyle = color; ctx.lineWidth = lw; rr(ctx, x + lw / 2, y + lw / 2, w - lw, h - lw, r); ctx.stroke(); }
function ellipsize(ctx, text, max) {
  if (max <= 0) return '';
  if (ctx.measureText(text).width <= max) return text;
  let lo = 0, hi = text.length;
  while (lo < hi) { const m = (lo + hi + 1) >> 1; if (ctx.measureText(text.slice(0, m) + '…').width <= max) lo = m; else hi = m - 1; }
  return text.slice(0, lo).trimEnd() + '…';
}
// Text at a baseline; returns the drawn width.
function txt(ctx, s, x, y, o = {}) {
  font(ctx, o.w || 400, o.size || 14);
  ctx.fillStyle = o.color || '#000';
  ctx.textAlign = o.align || 'left';
  ctx.textBaseline = 'alphabetic';
  if (o.track) ctx.letterSpacing = `${o.track * (o.size || 14)}px`;
  const t = o.max ? ellipsize(ctx, s, o.max) : s;
  ctx.fillText(t, x, y);
  const w = ctx.measureText(t).width;
  if (o.track) ctx.letterSpacing = '0px';
  ctx.textAlign = 'left';
  return w;
}
function measure(ctx, s, w, size) { font(ctx, w, size); return ctx.measureText(s).width; }
function wrap(ctx, s, max, lines, w = 400, size = 14) {
  font(ctx, w, size);
  const words = s.split(' '), out = [];
  let cur = '';
  for (let i = 0; i < words.length; i++) {
    const t = cur ? cur + ' ' + words[i] : words[i];
    if (ctx.measureText(t).width <= max) { cur = t; continue; }
    if (out.length === lines - 1) { out.push(ellipsize(ctx, [cur, ...words.slice(i)].join(' '), max)); return out; }
    out.push(cur); cur = words[i];
  }
  if (cur) out.push(cur);
  return out.slice(0, lines);
}
function para(ctx, s, x, y, max, lh, o) {
  const ls = wrap(ctx, s, max, o.lines || 9, o.w || 400, o.size || 14);
  ls.forEach((l, i) => txt(ctx, l, x, y + i * lh, o));
  return ls.length;
}
// A pill button. kind: primary | paper | sunk | quiet | danger | ink. Returns its width.
function button(ctx, c, x, y, label, o = {}) {
  const h = o.h || 34, size = o.size || 13.5, isz = o.isz || Math.round(size * 1.25);
  const iw = o.icon ? isz + (label ? 7 : 0) : 0;
  const tw = label ? measure(ctx, label, o.weight || 600, size) : 0;
  const w = o.width || Math.round(tw + iw + (label ? h * 0.95 : 0) + (label ? 0 : h));
  const k = o.kind || 'paper';
  const bg = { primary: c.accent, paper: c.paper, sunk: c.paper2, quiet: 'rgba(0,0,0,0)', danger: c.danger, ink: c.ink, soft: c.accentSoft }[k];
  const fg = { primary: c.onAccent, danger: c.onDanger, ink: c.inkInv, soft: c.accentInk }[k] || c.ink;
  if (k !== 'quiet') fillRR(ctx, x, y, w, h, h / 2, bg);
  if (k === 'paper') strokeRR(ctx, x, y, w, h, h / 2, c.line, 1);
  let cx = x + (w - tw - iw) / 2;
  if (o.icon) { icon(ctx, o.icon, cx, y + (h - isz) / 2, isz, o.iconColor || fg, 1.9); cx += iw; }
  if (label) txt(ctx, label, cx, y + h / 2 + size * 0.36, { w: o.weight || 600, size, color: o.color || fg });
  return w;
}
function iconBtn(ctx, c, x, y, s, name, o = {}) {
  if (o.bg) { ctx.fillStyle = o.bg; ctx.beginPath(); ctx.arc(x + s / 2, y + s / 2, s / 2, 0, Math.PI * 2); ctx.fill(); }
  const isz = o.isz || s * 0.5;
  icon(ctx, name, x + (s - isz) / 2, y + (s - isz) / 2, isz, o.color || c.ink, o.lw || 1.8);
}
function avatar(ctx, c, x, y, s, initials, o = {}) {
  ctx.fillStyle = o.bg || c.paper3;
  ctx.beginPath(); ctx.arc(x + s / 2, y + s / 2, s / 2, 0, Math.PI * 2); ctx.fill();
  if (initials) txt(ctx, initials, x + s / 2, y + s / 2 + s * 0.15, { w: 650, size: s * 0.38, color: o.fg || c.ink2, align: 'center', track: -0.02 });
  else icon(ctx, 'person', x + s * 0.25, y + s * 0.25, s * 0.5, o.fg || c.ink2, 1.7);
}
function appTile(ctx, x, y, s, t) {
  fillRR(ctx, x, y, s, s, s * 0.28, t.bg);
  if (t.glyph) icon(ctx, t.glyph, x + s * 0.22, y + s * 0.22, s * 0.56, t.fg || '#fff', 1.9);
  else txt(ctx, t.mono || '?', x + s / 2, y + s / 2 + s * 0.17, { w: 700, size: s * 0.46, color: t.fg || '#fff', align: 'center' });
}
function dot(ctx, x, y, r, color) { ctx.fillStyle = color; ctx.beginPath(); ctx.arc(x, y, r, 0, Math.PI * 2); ctx.fill(); }
function spinner(ctx, x, y, r, color, a = 0.6) {
  ctx.strokeStyle = color; ctx.lineWidth = Math.max(1.5, r * 0.28); ctx.lineCap = 'round';
  ctx.beginPath(); ctx.arc(x, y, r, a, a + Math.PI * 1.45); ctx.stroke();
}
function sw(ctx, c, x, y, on) {
  // the app's switch: 44 x 26, knob 20
  fillRR(ctx, x, y, 40, 24, 12, on ? c.accent : c.paper3);
  dot(ctx, on ? x + 28 : x + 12, y + 12, 9, on ? c.onAccent : c.paper);
  if (!on) { ctx.strokeStyle = c.line; ctx.lineWidth = 1; ctx.beginPath(); ctx.arc(x + 12, y + 12, 9, 0, Math.PI * 2); ctx.stroke(); }
}
// Floating things (toasts, call window, selection bar) carry the --pop shadow.
function floatCard(ctx, c, x, y, w, h, r) {
  ctx.save();
  ctx.shadowColor = c.pop; ctx.shadowBlur = 26; ctx.shadowOffsetY = 10;
  fillRR(ctx, x, y, w, h, r, c.paper);
  ctx.restore();
  ctx.save(); ctx.shadowColor = 'rgba(0,0,0,0.08)'; ctx.shadowBlur = 2; ctx.shadowOffsetY = 1;
  fillRR(ctx, x, y, w, h, r, c.paper); ctx.restore();
  if (c === TOKENS.dark) strokeRR(ctx, x, y, w, h, r, c.line, 1);
}
// The radial falloff of an object's shadow on the desk (DESIGN 3.5): the one physical gradient.
function deskShadow(ctx, c, cx, by, w) {
  const h = Math.max(6, Math.min(26, w * 0.07));
  for (const [k, kh, col] of [[1.35, 3.2, c.ambient], [0.92, 1, c.contact]]) {
    ctx.save();
    ctx.translate(cx, by);
    ctx.scale(w * k / 2, h * kh / 2);
    const g = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
    g.addColorStop(0, col); g.addColorStop(1, 'rgba(0,0,0,0)');
    ctx.fillStyle = g;
    ctx.beginPath(); ctx.arc(0, 0, 1, 0, Math.PI * 2); ctx.fill();
    ctx.restore();
  }
}

// Faces into offscreen canvases, cached by content (paintFace is the same painter the 3D glass uses).
const faceCache = new Map();
function faceCanvas(w, h, face, scale) {
  const W = Math.max(8, Math.round(w * scale)), H = Math.max(8, Math.round(h * scale));
  const key = `${W}x${H}|${JSON.stringify(face, (k, v) => (v instanceof HTMLCanvasElement ? 'cv' : v))}`;
  if (face.mode !== 'live' && faceCache.has(key)) return faceCache.get(key);
  const cv = document.createElement('canvas');
  cv.width = W; cv.height = H;
  cv.getContext('2d', { willReadFrequently: true });
  paintFace(cv, face);
  if (face.mode !== 'live') { faceCache.set(key, cv); if (faceCache.size > 60) faceCache.delete(faceCache.keys().next().value); }
  return cv;
}

// ------------------------------------------------------------------ flat devices (generic model specs, mm)
// Draws a phone standing with its bottom at y = by, centred on cx, h px tall. Returns the glass rect.
function drawPhone(ctx, c, cx, by, h, o = {}) {
  const s = h / 158, w = 72 * s, x = cx - w / 2, y = by - h;
  if (!o.noShadow) deskShadow(ctx, c, cx, by, w);
  ctx.save();
  if (o.rock) { ctx.translate(cx, y + h * 0.85); ctx.rotate(o.rock); ctx.translate(-cx, -(y + h * 0.85)); }
  // side buttons
  fillRR(ctx, x + w - 0.6 * s, y + 38 * s, 2 * s, 12 * s, s, c.graphite);
  fillRR(ctx, x + w - 0.6 * s, y + 56 * s, 2 * s, 20 * s, s, c.graphite);
  fillRR(ctx, x, y, w, h, 9 * s, c.graphite);
  strokeRR(ctx, x, y, w, h, 9 * s, c.graphiteHi, Math.max(1, 1.2 * s * 0.6));
  if (c.rim !== TOKENS.light.rim) strokeRR(ctx, x - 1, y - 1, w + 2, h + 2, 9 * s + 1, c.rim, 1);
  const g = { x: x + 2.2 * s, y: y + 2.6 * s, w: w - 4.4 * s, h: h - 5.4 * s, r: 7.4 * s };
  fillRR(ctx, g.x, g.y, g.w, g.h, g.r, '#0C0D0F');
  ctx.save();
  rr(ctx, g.x, g.y, g.w, g.h, g.r); ctx.clip();
  if (o.live) ctx.drawImage(o.live, g.x, g.y, g.w, g.h);
  else if (o.paintGlass) o.paintGlass(ctx, g);
  else if (o.face) ctx.drawImage(faceCanvas(g.w, g.h, Object.assign({ kind: 'phone' }, o.face), o.scale || 2), g.x, g.y, g.w, g.h);
  ctx.restore();
  dot(ctx, cx, g.y + 2.4 * s, 1.6 * s, '#000');
  ctx.restore();
  return g;
}
function drawTablet(ctx, c, cx, by, h, o = {}) {
  const s = h / 172, w = 248 * s, x = cx - w / 2, y = by - h;
  if (!o.noShadow) deskShadow(ctx, c, cx, by, w);
  fillRR(ctx, x + 22 * s, y - 1.6 * s, 14 * s, 2.4 * s, s, c.graphite);
  fillRR(ctx, x + 200 * s, y - 1.6 * s, 22 * s, 2.4 * s, s, c.graphite);
  fillRR(ctx, x, y, w, h, 10 * s, c.graphite);
  strokeRR(ctx, x, y, w, h, 10 * s, c.graphiteHi, 1);
  const g = { x: x + 9 * s, y: y + 9 * s, w: w - 18 * s, h: h - 18 * s, r: 3.5 * s };
  fillRR(ctx, g.x, g.y, g.w, g.h, g.r, '#0C0D0F');
  ctx.save(); rr(ctx, g.x, g.y, g.w, g.h, g.r); ctx.clip();
  if (o.face) ctx.drawImage(faceCanvas(g.w, g.h, Object.assign({ kind: 'tablet' }, o.face), o.scale || 2), g.x, g.y, g.w, g.h);
  ctx.restore();
  return g;
}
function drawDesktop(ctx, c, cx, by, h, o = {}) {
  // monitor 560 x 330 on a stand, tower 160 x 350 tucked behind its right side
  const bh = 330 + 96 * 0.55 + 10, s = h / bh, fw = 560 * s, fh = 330 * s;
  const bw = (560 - 72 + 160) * s, x = cx - bw / 2, y = by - h;
  if (!o.noShadow) deskShadow(ctx, c, cx, by, bw);
  const tx = x + (560 - 72) * s, ty = by - 350 * s;
  fillRR(ctx, tx, ty, 160 * s, 350 * s, 3.2 * s, c.carbon);
  dot(ctx, tx + 80 * s, ty + 19 * s, 3 * s, '#E8EAED');
  fillRR(ctx, x + fw / 2 - 20 * s, y + fh - 6 * s, 40 * s, by - 10 * s - (y + fh - 6 * s), 2 * s, c.alu);
  fillRR(ctx, x + fw / 2 - 105 * s, by - 10 * s, 210 * s, 10 * s, 3 * s, c.alu);
  fillRR(ctx, x, y, fw, fh, 5 * s, c.carbon);
  const g = { x: x + 8 * s, y: y + 8 * s, w: fw - 16 * s, h: fh - 28 * s, r: s };
  fillRR(ctx, g.x, g.y, g.w, g.h, g.r, '#0C0D0F');
  ctx.save(); rr(ctx, g.x, g.y, g.w, g.h, g.r); ctx.clip();
  if (o.face) ctx.drawImage(faceCanvas(g.w, g.h, Object.assign({ kind: 'pc' }, o.face), o.scale || 2), g.x, g.y, g.w, g.h);
  ctx.restore();
  return g;
}
function drawLaptop(ctx, c, cx, by, h, o = {}) {
  const bh = 204 + 12, s = h / bh, lw = 304 * s, lh = 204 * s, bw = 322 * s;
  const x = cx - lw / 2, y = by - h;
  if (!o.noShadow) deskShadow(ctx, c, cx, by, bw);
  fillRR(ctx, x, y, lw, lh, [6 * s, 6 * s, s, s], c.alu);
  fillRR(ctx, cx - bw / 2, by - 12 * s, bw, 12 * s, [1.6 * s, 1.6 * s, 5 * s, 5 * s], c.alu);
  const g = { x: x + 6.5 * s, y: y + 9 * s, w: lw - 13 * s, h: lh - 22 * s, r: 1.5 * s };
  fillRR(ctx, g.x, g.y, g.w, g.h, g.r, '#0C0D0F');
  ctx.save(); rr(ctx, g.x, g.y, g.w, g.h, g.r); ctx.clip();
  if (o.face) ctx.drawImage(faceCanvas(g.w, g.h, Object.assign({ kind: 'laptop' }, o.face), o.scale || 2), g.x, g.y, g.w, g.h);
  ctx.restore();
  return g;
}
function ghostPhone(ctx, c, cx, by, h) {
  const s = h / 158, w = 72 * s, x = cx - w / 2, y = by - h;
  fillRR(ctx, x, y, w, h, 9 * s, c.wall);
  strokeRR(ctx, x, y, w, h, 9 * s, c.ink3, 1.5);
  strokeRR(ctx, x + 2.2 * s, y + 2.6 * s, w - 4.4 * s, h - 5.4 * s, 7.4 * s, c.ink3, 1);
}
function desk(ctx, c, W, top, H) {
  ctx.fillStyle = c.desk; ctx.fillRect(0, top, W, H - top);
  ctx.fillStyle = c.deskLip; ctx.fillRect(0, top, W, 1);
  ctx.fillStyle = c.deskEdge; ctx.fillRect(0, H - 14, W, 14);
}

// ------------------------------------------------------------------ the desktop window's frame
function topBar(ctx, c, W, o = {}) {
  icon(ctx, 'hub', 20, 15, 22, c.ink, 1.6);
  txt(ctx, 'AxiHub', 49, 32, { w: 650, size: 16, color: c.ink });
  const icons = ['xfer', 'log', 'gear'];
  icons.forEach((n, i) => {
    const x = W - 20 - 36 * (icons.length - i);
    icon(ctx, n, x + 7, 15, 21, c.ink, 1.75);
    if (n === 'xfer' && o.xferCount) { fillRR(ctx, x + 22, 9, 17, 17, 8.5, c.accent); txt(ctx, String(o.xferCount), x + 30.5, 21.5, { w: 700, size: 11, color: c.onAccent, align: 'center' }); }
  });
  if (o.papers) {
    const opts = ['Overview', 'Messages', 'Calls', 'Files'];
    const counts = o.counts || {};
    const ws = opts.map((t) => measure(ctx, t, 600, 13.5) + 28 + (counts[t] ? 24 : 0));
    const tw = ws.reduce((a, b) => a + b, 0) + 8;
    let x = (W - tw) / 2;
    fillRR(ctx, x, 7, tw, 38, 19, c.paper3);
    x += 4;
    opts.forEach((t, i) => {
      const on = t === o.papers;
      if (on) {
        ctx.save(); ctx.shadowColor = 'rgba(0,0,0,0.12)'; ctx.shadowBlur = 6; ctx.shadowOffsetY = 1;
        fillRR(ctx, x, 11, ws[i], 30, 15, c.paper); ctx.restore();
      }
      txt(ctx, t, x + 14, 31, { w: 600, size: 13.5, color: on ? c.ink : c.ink2 });
      if (counts[t]) {
        const cx = x + 14 + measure(ctx, t, 600, 13.5) + 8;
        fillRR(ctx, cx, 17, 18, 18, 9, c.accent);
        txt(ctx, String(counts[t]), cx + 9, 30, { w: 700, size: 11, color: c.onAccent, align: 'center' });
      }
      x += ws[i];
    });
  }
}
// The device's status line: live dot, link and latency, battery, network. Returns the line's end x.
function statusLine(ctx, c, x, y, o = {}) {
  dot(ctx, x + 4, y - 4.5, 4, c.live);
  let cx = x + 14;
  const parts = o.parts || ['Connected directly · 21 ms', '64% battery', 'Home Wi-Fi'];
  parts.forEach((p) => { cx += txt(ctx, p, cx, y, { size: o.size || 13.5, color: c.ink2 }) + 14; });
  if (o.extra) { if (o.extraIcon) { icon(ctx, o.extraIcon, cx, y - 13, 16, c.accentInk, 1.8); cx += 21; } cx += txt(ctx, o.extra, cx, y, { size: o.size || 13.5, w: 600, color: o.extraColor || c.accentInk }) + 14; }
  return cx;
}
function deviceHead(ctx, c, o = {}) {
  icon(ctx, 'back', 18, 62, 16, c.ink2, 2);
  txt(ctx, 'All devices', 37, 75, { w: 600, size: 13.5, color: c.ink2 });
  txt(ctx, o.name || 'Phone', 20, 118, { w: 700, size: 36, color: c.ink, track: -0.03 });
  statusLine(ctx, c, 21, 146, o);
}
function paperHead(ctx, c, o = {}) {
  icon(ctx, 'back', 18, 64, 16, c.ink2, 2);
  txt(ctx, 'All devices', 37, 77, { w: 600, size: 13.5, color: c.ink2 });
  const nw = txt(ctx, o.name || 'Phone', 130, 80, { w: 700, size: 23, color: c.ink, track: -0.022 });
  statusLine(ctx, c, 130 + nw + 16, 77, { size: 12.5, parts: o.parts });
}
// The rail of a paper: the device standing on its slice of desk.
function rail(ctx, c, H, o = {}) {
  const top = H - 70;
  ctx.fillStyle = c.desk; ctx.fillRect(0, top, 188, 70);
  ctx.fillStyle = c.deskLip; ctx.fillRect(0, top, 188, 1);
  return drawPhone(ctx, c, 94, top + 22, 300, { face: o.face || phoneFace() });
}
const phoneFace = (extra = {}) => Object.assign({ mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 64, notes: [{ initials: 'MO', title: 'Maya Okafor' }], count: 2 }, extra);

// ------------------------------------------------------------------ cards of the device page's column
function card(ctx, c, x, y, w, h) { fillRR(ctx, x, y, w, h, 16, c.paper); if (c === TOKENS.dark) strokeRR(ctx, x, y, w, h, 16, 'rgba(255,255,255,0.02)', 1); }
function cardHead(ctx, c, x, y, title, sub, link, linkIcon, w) {
  const tw = txt(ctx, title, x, y, { w: 680, size: 17, color: c.ink });
  if (sub) txt(ctx, sub, x + tw + 8, y - 1, { size: 12, color: c.ink2 });
  if (link) {
    const lw = measure(ctx, link, 600, 13);
    txt(ctx, link, x + w - lw, y - 1, { w: 600, size: 13, color: c.accentInk });
    if (linkIcon) icon(ctx, linkIcon, x + w - lw - 19, y - 14, 15, c.accentInk, 1.9);
  }
}
// The invitation beside a device whose screen can be shown (DESIGN 5.3, "off, can show").
function inviteCard(ctx, c, x, y, w) {
  card(ctx, c, x, y, w, 150);
  txt(ctx, 'See and use its screen', x + 20, y + 38, { w: 680, size: 17, color: c.ink });
  txt(ctx, 'Over Wi-Fi. Your pointer and keyboard go', x + 20, y + 62, { size: 12.5, color: c.ink2 });
  txt(ctx, 'to the phone.', x + 20, y + 79, { size: 12.5, color: c.ink2 });
  button(ctx, c, x + 20, y + 96, 'Show its screen', { kind: 'primary', icon: 'screen', width: w - 40, h: 40, size: 14, isz: 17 });
}
function actionsCard(ctx, c, x, y, w, facts) {
  const h = facts ? 118 : 70;
  card(ctx, c, x, y, w, h);
  const bw = (w - 32 - 12) / 3;
  [['bell', 'Ring'], ['upload', 'Send file'], ['link', 'Send link']].forEach(([ic, l], i) => button(ctx, c, x + 16 + i * (bw + 6), y + 16, l, { icon: ic, width: bw, h: 38, size: 13.5, isz: 16 }));
  if (facts) facts.forEach(([k, v], i) => { txt(ctx, k, x + 16, y + 79 + i * 22, { size: 13, color: c.ink2 }); txt(ctx, v, x + 76, y + 79 + i * 22, { w: 560, size: 13, color: c.ink, max: w - 92 }); });
  return h;
}
const DEFAULT_NOTES = [
  { initials: 'MO', app: 'Message', time: '09:42', title: 'Maya Okafor', text: 'Can you send me the address again? I left it on my desk.' },
  { tile: { bg: '#E8A33C', fg: '#1d1300', glyph: 'clock' }, app: 'Calendar', time: '09:30', title: 'Flat viewing at 18:00', text: '14 Harbour Lane, flat 3. Bring the deposit form.' },
];
function noteSlip(ctx, c, x, y, w, n, o = {}) {
  const lines = wrap(ctx, n.text || '', w - 70, o.maxLines || 2, 400, 13.5);
  const h = 58 + lines.length * 19 + (n.action ? 44 : 0);
  fillRR(ctx, x, y, w, h, 12, o.hi ? c.accentSoft : c.paper2);
  if (n.initials) avatar(ctx, c, x + 12, y + 12, 32, n.initials, { bg: c.paper3 });
  else if (n.tile) appTile(ctx, x + 12, y + 12, 32, n.tile);
  txt(ctx, `${n.app} · ${n.time}`, x + 54, y + 26, { size: 12, color: c.ink2 });
  txt(ctx, n.title, x + 54, y + 46, { w: 650, size: 14.5, color: c.ink, max: w - 90 });
  lines.forEach((l, i) => txt(ctx, l, x + 54, y + 66 + i * 19, { size: 13.5, color: c.ink }));
  icon(ctx, 'x', x + w - 30, y + 14, 15, c.ink2, 2);
  if (n.action) button(ctx, c, x + 54, y + h - 42, n.action, { icon: n.action === 'Reply' ? 'reply' : 'copy', h: 30, size: 12.5, isz: 14 });
  return h;
}
function notificationsCard(ctx, c, x, y, w, notes, o = {}) {
  const inner = [];
  let h = 54;
  notes.forEach((n) => { h += 0; inner.push(n); });
  // measure first
  const hs = notes.map((n) => 58 + wrap(ctx, n.text || '', w - 32 - 70, 2, 400, 13.5).length * 19 + (n.action ? 44 : 0));
  h = 52 + hs.reduce((a, b) => a + b + 8, 0) + 8;
  card(ctx, c, x, y, w, h);
  cardHead(ctx, c, x + 16, y + 32, 'Notifications', `${notes.length} on the phone now`, 'History', 'hist', w - 32);
  let cy = y + 48;
  notes.forEach((n, i) => { noteSlip(ctx, c, x + 12, cy, w - 24, n, { hi: o.hiFirst && i === 0 }); cy += hs[i] + 8; });
  return h;
}
function clipboardCard(ctx, c, x, y, w, o = {}) {
  const h = 186;
  card(ctx, c, x, y, w, h);
  cardHead(ctx, c, x + 16, y + 32, 'Clipboard', 'Copies sync by themselves', null, null, w - 32);
  const val = o.value || '14 Harbour Lane, flat 3';
  const s1 = { x: x + 12, y: y + 48, w: w - 24, h: 70 };
  fillRR(ctx, s1.x, s1.y, s1.w, s1.h, 12, o.hi ? c.accentSoft : c.paper2);
  txt(ctx, 'Last copied with Phone ·', s1.x + 12, s1.y + 19, { size: 12, color: c.ink2 });
  txt(ctx, 'from this PC, 09:41', s1.x + 12, s1.y + 35, { size: 12, color: c.ink2 });
  txt(ctx, val, s1.x + 12, s1.y + 57, { w: 600, size: 14, color: c.accentInk, max: s1.w - 128 });
  const bw = measure(ctx, 'Copy here', 600, 13) + 52;
  button(ctx, c, s1.x + s1.w - bw - 10, s1.y + 19, o.done ? 'Copied' : 'Copy here', { icon: o.done ? 'check' : 'copy', h: 32, size: 13, isz: 15 });
  const s2 = { x: x + 12, y: y + 126, w: w - 24, h: 50 };
  fillRR(ctx, s2.x, s2.y, s2.w, s2.h, 12, c.paper2);
  txt(ctx, "On this PC's clipboard · 09:41", s2.x + 12, s2.y + 20, { size: 12, color: c.ink2, max: s2.w - 100 });
  txt(ctx, val, s2.x + 12, s2.y + 40, { w: 600, size: 13.5, color: c.ink, max: s2.w - 100 });
  button(ctx, c, s2.x + s2.w - 76, s2.y + 10, 'Send', { icon: 'send', h: 30, size: 12.5, isz: 14 });
  return h;
}
function filesCard(ctx, c, x, y, w, o = {}) {
  const h = o.transfer ? 150 : 104;
  card(ctx, c, x, y, w, h);
  cardHead(ctx, c, x + 16, y + 32, 'Files', null, 'All transfers', null, w - 32);
  fillRR(ctx, x + 12, y + 46, w - 24, 48, 12, o.over ? c.accentSoft : c.paper2);
  if (o.over) strokeRR(ctx, x + 12, y + 46, w - 24, 48, 12, c.accent, 1.5);
  fillRR(ctx, x + 22, y + 54, 32, 32, 9, c.paper);
  icon(ctx, 'down', x + 29, y + 61, 18, c.ink2, 1.9);
  txt(ctx, 'Drop files on Phone', x + 64, y + 66, { w: 620, size: 13.5, color: c.ink });
  txt(ctx, 'Here, or on the device itself', x + 64, y + 84, { size: 12, color: c.ink2 });
  if (o.transfer) {
    const t = o.transfer, ty = y + 112;
    icon(ctx, 'upload', x + 16, ty - 2, 16, c.ink2, 1.9);
    txt(ctx, t.name, x + 40, ty + 11, { w: 560, size: 13, color: c.ink, max: w - 130 });
    txt(ctx, t.done ? 'Sent · 09:45' : `${Math.round(t.progress * 100)}%`, x + w - 16, ty + 11, { size: 12.5, color: c.ink2, align: 'right' });
    if (!t.done) { fillRR(ctx, x + 40, ty + 20, w - 56, 4, 2, c.paper3); fillRR(ctx, x + 40, ty + 20, Math.max(4, (w - 56) * t.progress), 4, 2, c.accent); }
  }
  return h;
}
function toast(ctx, c, W, H, o) {
  const w = 352, x = W - w - 20;
  const lines = wrap(ctx, o.text, w - 80, 2, 400, 13.5);
  const h = 86 + lines.length * 19 + (o.actions ? 44 : 0);
  const y = H - h - 20 + (o.dy || 0);
  ctx.save();
  ctx.globalAlpha = o.alpha == null ? 1 : o.alpha;
  floatCard(ctx, c, x, y, w, h, 18);
  if (o.initials) avatar(ctx, c, x + 16, y + 16, 38, o.initials);
  else if (o.tileIcon) { fillRR(ctx, x + 16, y + 16, 38, 38, 11, c.paper2); icon(ctx, o.tileIcon, x + 25, y + 25, 20, o.tileColor || c.live, 2); }
  txt(ctx, o.meta, x + 66, y + 32, { size: 12, color: c.ink2, max: w - 110 });
  txt(ctx, o.title, x + 66, y + 53, { w: 650, size: 15, color: c.ink, max: w - 100 });
  lines.forEach((l, i) => txt(ctx, l, x + 66, y + 74 + i * 19, { size: 13.5, color: o.subColor || c.ink }));
  icon(ctx, 'x', x + w - 34, y + 16, 15, c.ink2, 2);
  if (o.actions) {
    let bx = x + 66;
    o.actions.forEach((a, i) => { bx += button(ctx, c, bx, y + h - 46, a, { kind: i === 0 ? 'sunk' : 'quiet', icon: a === 'Reply' ? 'reply' : a === 'Show in folder' ? 'folder' : null, h: 32, size: 13, isz: 15 }) + 6; });
  }
  ctx.restore();
}

// ------------------------------------------------------------------ PC screens
function pcPair(ctx, c, W, H, st) {
  topBar(ctx, c, W);
  icon(ctx, 'back', 18, 62, 16, c.ink2, 2);
  txt(ctx, 'All devices', 37, 75, { w: 600, size: 13.5, color: c.ink2 });
  txt(ctx, 'Add a device', 20, 114, { w: 700, size: 30, color: c.ink, track: -0.025 });
  if (!st.matched) { spinner(ctx, 28, 138, 6, c.ink2, (st.spin || 0.6)); txt(ctx, 'Open AxiHub on the other device. Computers on Home Wi-Fi appear here.', 42, 143, { size: 13.5, color: c.ink2 }); }
  desk(ctx, c, W, 384, H);
  if (st.matched) drawPhone(ctx, c, 214, 404, 214, { face: phoneFace({ density: 'm', notes: [], count: 0 }) });
  else ghostPhone(ctx, c, 214, 404, 214);
  txt(ctx, 'Phone', 214, 432, { w: 650, size: 15.5, color: c.ink, align: 'center' });
  txt(ctx, 'Android 16', 214, 452, { size: 12.5, color: c.ink2, align: 'center' });
  const x = 430, y = st.matched ? 196 : 168, w = 470, h = st.matched ? 170 : 256;
  floatCard(ctx, c, x, y, w, h, 22);
  if (st.matched) {
    dot(ctx, x + 50, y + 54, 22, c.paper2);
    icon(ctx, 'check', x + 38, y + 42, 24, c.live, 2.4);
    txt(ctx, 'Phone is on your desk', x + 86, y + 61, { w: 680, size: 21, color: c.ink });
    txt(ctx, 'You can send it things and see its notifications from here.', x + 32, y + 104, { size: 13.5, color: c.ink2 });
    button(ctx, c, x + 32, y + 120, 'See your devices', { kind: 'primary', h: 38, size: 14 });
    return {};
  }
  txt(ctx, 'Does Phone show this code?', x + 32, y + 48, { w: 680, size: 21, color: c.ink });
  const digits = st.code || '416902', size = 56, cell = size * 0.66, gap = size * 0.4;
  let dx = x + 32;
  for (let i = 0; i < 6; i++) {
    const r = st.rise == null ? 1 : Math.min(1, Math.max(0, st.rise * 6 - i));
    ctx.save(); ctx.globalAlpha = r;
    txt(ctx, digits[i], dx + cell / 2, y + 116 + (1 - r) * 14, { w: 700, size, color: c.ink, align: 'center' });
    ctx.restore();
    dx += cell + (i === 2 ? gap : 0);
  }
  para(ctx, "Compare all six digits. If they differ, someone else may be trying to pair: choose They don't match.", x + 32, y + 150, w - 64, 19, { size: 13.5, color: c.ink2, lines: 2 });
  let bx = x + 32;
  bx += button(ctx, c, bx, y + 186, 'Codes match', { kind: 'primary', icon: 'check', h: 40, size: 14, isz: 16 }) + 8;
  button(ctx, c, bx, y + 186, "They don't match", { h: 40, size: 14 });
  txt(ctx, `Expires in ${st.expires || '1:59'}`, x + 32, y + 244, { size: 12.5, color: c.ink2 });
  const lx = x + 140, lw = w - 172;
  fillRR(ctx, lx, y + 238, lw, 4, 2, c.paper3);
  fillRR(ctx, lx, y + 238, lw * (st.left == null ? 0.99 : st.left), 4, 2, c.ink2);
  return {};
}

function pcDevice(ctx, c, W, H, st) {
  topBar(ctx, c, W, { papers: 'Overview', counts: st.counts || { Messages: 1 }, xferCount: st.transfer && !st.transfer.done ? 1 : 0 });
  const ringing = !!st.ringing;
  deviceHead(ctx, c, ringing ? { extra: 'Ringing', extraIcon: 'bell' } : {});
  ctx.fillStyle = c.desk; ctx.fillRect(0, 520, 640, H - 520); ctx.fillStyle = c.deskLip; ctx.fillRect(0, 520, 640, 1);
  const face = ringing ? { mode: 'ringing', em: 26 } : st.transfer && !st.transfer.done ? { mode: 'receiving', progress: st.transfer.progress, file: st.transfer.name, em: 26 }
    : st.transfer && st.transfer.done ? { mode: 'sent', file: st.transfer.name, em: 26 } : phoneFace({ density: 'm', em: 0, notes: (st.notes || DEFAULT_NOTES).slice(0, 2).map((n) => ({ initials: n.initials, mono: n.tile && 'C', bg: n.tile && n.tile.bg, title: n.title, text: n.text })), count: (st.notes || DEFAULT_NOTES).length, clip: st.clip ? { text: '14 Harbour Lane, flat 3', icon: 'copy', fresh: true } : null });
  if (face.em === 0) delete face.em;
  drawPhone(ctx, c, 170, 540, 360, { face, rock: st.rock || 0 });
  if (!ringing && !st.transfer) inviteCard(ctx, c, 330, 270, 280);
  // column
  const x = 652, w = 352;
  ctx.save(); rr(ctx, x - 4, 52, w + 8, H - 52, 0); ctx.clip();
  let y = 60;
  y += actionsCard(ctx, c, x, y, w, [['Screen', 'Ready over Wi-Fi'], ['Model', 'Android 16']]) + 10;
  if (st.transfer) { y += filesCard(ctx, c, x, y, w, { transfer: st.transfer }) + 10; }
  if (st.clip) { y += clipboardCard(ctx, c, x, y, w, { hi: true }) + 10; }
  y += notificationsCard(ctx, c, x, y, w, (st.notes || DEFAULT_NOTES).map((n, i) => (i === 0 && !n.action ? Object.assign({ action: 'Reply' }, n) : n)), { hiFirst: !!st.newNote }) + 10;
  if (!st.clip) y += clipboardCard(ctx, c, x, y, w) + 10;
  if (!st.transfer) filesCard(ctx, c, x, y, w);
  ctx.restore();
  if (st.toast) toast(ctx, c, W, H, { initials: st.toast.initials || 'MO', meta: `${st.toast.app || 'Message'} · Phone · ${st.toast.time || '09:42'}`, title: st.toast.who || 'Maya Okafor', text: st.toast.text || 'Can you send me the address again?', actions: ['Reply', 'Open'], alpha: st.toast.alpha, dy: st.toast.dy });
  if (st.transfer && st.transfer.done && st.transfer.toast !== false) toast(ctx, c, W, H, { tileIcon: 'check', meta: 'Sent · just now', title: `${st.transfer.name} is on Phone`, text: 'In Downloads. It opens from the notification there.', subColor: c.ink2, actions: ['Show in folder'], alpha: st.transfer.alpha });
  return {};
}

function remoteCard(ctx, c, x, y, w, st) {
  const h = 352;
  card(ctx, c, x, y, w, h);
  let cy = y + 30;
  txt(ctx, 'Your pointer', x + 18, cy, { w: 600, size: 12.5, color: c.ink2 });
  cy += 12;
  fillRR(ctx, x + 18, cy, w - 36, 40, 20, c.paper3);
  const half = (w - 44) / 2, touch = (st.mode || 'touch') === 'touch';
  ctx.save(); ctx.shadowColor = 'rgba(0,0,0,0.12)'; ctx.shadowBlur = 6; ctx.shadowOffsetY = 1;
  fillRR(ctx, x + 22 + (touch ? 0 : half), cy + 4, half, 32, 16, c.paper); ctx.restore();
  [['touch', 'Touch'], ['mouse', 'Mouse']].forEach(([ic, l], i) => {
    const bx = x + 22 + i * half, tw = measure(ctx, l, 600, 13.5) + 22;
    icon(ctx, ic, bx + (half - tw) / 2, cy + 11, 17, (i === 0) === touch ? c.ink : c.ink2, 1.8);
    txt(ctx, l, bx + (half - tw) / 2 + 22, cy + 25, { w: 600, size: 13.5, color: (i === 0) === touch ? c.ink : c.ink2 });
  });
  cy += 60;
  txt(ctx, touch ? 'Like a finger: dragging scrolls' : 'Like a mouse: dragging selects text', x + 18, cy, { size: 12.5, color: c.ink2 });
  cy += 28;
  txt(ctx, "The phone's buttons", x + 18, cy, { w: 600, size: 12.5, color: c.ink2 });
  cy += 10;
  fillRR(ctx, x + 18, cy, 132, 40, 20, c.paper2);
  ['navback', 'navhome', 'navrec'].forEach((n, i) => icon(ctx, n, x + 30 + i * 40, cy + 11, 18, c.ink, 1.8));
  fillRR(ctx, x + 158, cy, 90, 40, 20, c.paper2);
  ['voldown', 'volup'].forEach((n, i) => icon(ctx, n, x + 170 + i * 40, cy + 11, 18, c.ink, 1.8));
  cy += 70;
  txt(ctx, "While it's open", x + 18, cy, { w: 600, size: 12.5, color: c.ink2 });
  cy += 14;
  icon(ctx, 'vol', x + 18, cy + 4, 17, c.ink, 1.8);
  txt(ctx, 'Sound on this PC', x + 44, cy + 18, { w: 560, size: 13.5, color: c.ink });
  sw(ctx, c, x + w - 58, cy + 2, true);
  cy += 36;
  icon(ctx, 'eyeoff', x + 18, cy + 4, 17, c.ink, 1.8);
  txt(ctx, "Keep the phone's screen dark", x + 44, cy + 18, { w: 560, size: 13, color: c.ink, max: w - 104 });
  sw(ctx, c, x + w - 56, cy + 2, false);
  cy += 44;
  const bw = (w - 44) / 2;
  button(ctx, c, x + 18, cy, 'Own window', { kind: 'sunk', icon: 'popout', width: bw, h: 38, size: 13, isz: 15 });
  button(ctx, c, x + 26 + bw, cy, 'Stop', { kind: 'sunk', icon: 'x', width: bw, h: 38, size: 13, isz: 15 });
  return h;
}

function pcMirror(ctx, c, W, H, st, scale) {
  topBar(ctx, c, W, { papers: 'Overview', counts: { Messages: 1 } });
  deviceHead(ctx, c, { extra: 'Showing its screen', extraIcon: 'screen' });
  ctx.fillStyle = c.desk; ctx.fillRect(0, 528, 640, H - 528); ctx.fillStyle = c.deskLip; ctx.fillRect(0, 528, 640, 1);
  const g = drawPhone(ctx, c, 170, 548, 352, { live: st.live || null, face: st.live ? null : { mode: 'idle', density: 'l', battery: 64, network: 'Home Wi-Fi' } });
  if (st.ring) { ctx.strokeStyle = c.accent; ctx.lineWidth = 2; rr(ctx, g.x - 4, g.y - 4, g.w + 8, g.h + 8, g.r + 4); ctx.stroke(); }
  if (st.hint) {
    const t = st.mode === 'mouse' ? 'Your keyboard goes to Phone · Esc Esc to stop' : 'Click to control Phone';
    const tw = measure(ctx, t, 600, 12.5) + 28;
    fillRR(ctx, 170 - tw / 2, g.y - 36, tw, 26, 13, c.ink);
    txt(ctx, t, 170, g.y - 18.5, { w: 600, size: 12.5, color: c.inkInv, align: 'center' });
  }
  remoteCard(ctx, c, 318, 172, 296, st);
  const x = 652, w = 352;
  ctx.save(); rr(ctx, x - 4, 52, w + 8, H - 52, 0); ctx.clip();
  let y = 60;
  y += actionsCard(ctx, c, x, y, w, [['Screen', 'Showing here, over Wi-Fi'], ['Model', 'Android 16']]) + 10;
  notificationsCard(ctx, c, x, y, w, DEFAULT_NOTES.map((n, i) => (i === 0 ? Object.assign({ action: 'Reply' }, n) : n)));
  ctx.restore();
  return { slot: { x: g.x * scale, y: g.y * scale, w: g.w * scale, h: g.h * scale, r: g.r * scale } };
}

// Messages
const THREADS = [
  { who: 'Maya Okafor', ini: 'MO', time: '09:44', last: 'Got it, thank you! See you at seven.', unread: 1 },
  { who: 'Daniel Reyes', ini: 'DR', time: '08:52', last: 'You: Booked the table for Friday, 8 pm.' },
  { who: 'Mum', ini: 'M', time: '08:10', last: 'Call me when you are free, no rush.' },
  { who: '60124', ini: '', time: 'Yesterday', last: 'Your parcel is ready at the corner shop.' },
  { who: 'Sam Carter', ini: 'SC', time: 'Yesterday', last: 'You: Bring the board game?' },
  { who: 'Priya Shah', ini: 'PS', time: 'Tue', last: 'The photos from Sunday came out great.' },
  { who: '+1 555 0199', ini: '', time: 'Mon', last: 'Hi, is the bike still available?' },
];
const CONVO = [
  { me: false, t: 'Are we still on for dinner at Sam’s on Saturday?' },
  { me: true, t: 'Yes! I’m bringing bread and the lemon cake.' },
  { me: false, t: 'Perfect. Can you send me the address? I left it on my desk.', time: '09:40' },
  { me: true, t: '14 Harbour Lane, flat 3. Ring twice, the bell is quiet.', time: '09:41' },
];
function bubble(ctx, c, x, y, maxW, text, me, o = {}) {
  const lines = wrap(ctx, text, maxW - 28, 4, 400, 14);
  font(ctx, 400, 14);
  const w = Math.max(...lines.map((l) => ctx.measureText(l).width)) + 28;
  const h = lines.length * 19 + 16;
  const bx = me ? x + maxW - w : x;
  ctx.save(); if (o.alpha != null) ctx.globalAlpha = o.alpha;
  ctx.fillStyle = me ? c.ink : c.paper2;
  ctx.beginPath(); ctx.roundRect(bx, y, w, h, me ? [17, 17, o.tail ? 5 : 17, 17] : [17, 17, 17, o.tail ? 5 : 17]); ctx.fill();
  lines.forEach((l, i) => txt(ctx, l, bx + 14, y + 22 + i * 19, { size: 14, color: me ? c.inkInv : c.ink }));
  ctx.restore();
  return { h, x: bx, w };
}
function pcMessages(ctx, c, W, H, st) {
  topBar(ctx, c, W, { papers: 'Messages', counts: { Messages: st.arrived >= 1 ? 1 : 0 } });
  paperHead(ctx, c, {});
  rail(ctx, c, H, { face: phoneFace(st.arrived > 0.9 ? { notes: [{ initials: 'MO', title: 'Maya Okafor' }], count: 1 } : { notes: [], count: 0 }) });
  const px = 200, py = 100, pw = W - px - 20, ph = H - py - 16;
  fillRR(ctx, px, py, pw, ph, 16, c.paper);
  ctx.save(); rr(ctx, px, py, pw, ph, 16); ctx.clip();
  // list
  const lw = 290;
  ctx.fillStyle = c.line; ctx.fillRect(px + lw, py, 1, ph);
  fillRR(ctx, px + 12, py + 12, lw - 106, 38, 19, c.paper2);
  icon(ctx, 'search', px + 24, py + 22, 17, c.ink3, 1.9);
  txt(ctx, 'Search messages', px + 48, py + 36, { size: 13.5, color: c.ink3 });
  button(ctx, c, px + lw - 86, py + 12, 'New', { kind: 'primary', icon: 'pencil', h: 38, size: 13.5, isz: 15, width: 74 });
  let ry = py + 60;
  THREADS.forEach((t, i) => {
    const sel = i === 0;
    if (sel) fillRR(ctx, px + 8, ry, lw - 16, 58, 12, c.paper3);
    avatar(ctx, c, px + 18, ry + 11, 36, t.ini, { bg: sel ? c.paper2 : c.paper3 });
    const unread = t.unread && st.arrived >= 1;
    txt(ctx, t.who, px + 64, ry + 25, { w: unread ? 700 : 560, size: 14, color: c.ink, max: lw - 150 });
    txt(ctx, t.time, px + lw - 20, ry + 25, { w: unread ? 600 : 400, size: 12, color: unread ? c.accentInk : c.ink2, align: 'right' });
    const last = i === 0 ? (st.arrived >= 1 ? t.last : (st.sent ? `You: ${st.sent}` : 'You: 14 Harbour Lane, flat 3. Ring twice…')) : t.last;
    txt(ctx, last, px + 64, ry + 45, { size: 13, color: unread ? c.ink : c.ink2, max: lw - (unread ? 110 : 86) });
    if (unread) { fillRR(ctx, px + lw - 38, ry + 32, 18, 18, 9, c.accent); txt(ctx, '1', px + lw - 29, ry + 45, { w: 700, size: 11, color: c.onAccent, align: 'center' }); }
    ry += 60;
  });
  // conversation
  const cx = px + lw + 1, cw = pw - lw - 1;
  avatar(ctx, c, cx + 18, py + 12, 38, 'MO');
  txt(ctx, 'Maya Okafor', cx + 66, py + 31, { w: 680, size: 16.5, color: c.ink });
  txt(ctx, '+1 555 0142 · Personal SIM', cx + 66, py + 49, { size: 12.5, color: c.ink2 });
  button(ctx, c, cx + cw - 82, py + 15, 'Call', { icon: 'call', h: 32, size: 13, isz: 14, width: 66 });
  ctx.fillStyle = c.line; ctx.fillRect(cx, py + 62, cw, 1);
  // composer
  const comY = py + ph - 58;
  ctx.fillStyle = c.line; ctx.fillRect(cx, comY - 1, cw, 1);
  fillRR(ctx, cx + 14, comY + 10, 92, 38, 19, c.paper2);
  icon(ctx, 'sim', cx + 26, comY + 20, 16, c.ink2, 1.8);
  txt(ctx, 'Personal', cx + 46, comY + 34, { w: 600, size: 13, color: c.ink });
  fillRR(ctx, cx + 114, comY + 10, cw - 114 - 62, 38, 19, c.paper2);
  strokeRR(ctx, cx + 114, comY + 10, cw - 114 - 62, 38, 19, c.line, 1);
  txt(ctx, 'Text message to Maya Okafor', cx + 132, comY + 34, { size: 13.5, color: c.ink3 });
  dot(ctx, cx + cw - 33, comY + 29, 19, c.accent);
  icon(ctx, 'send', cx + cw - 42, comY + 20, 18, c.onAccent, 1.9);
  // messages, bottom-aligned above the composer
  const mx = cx + 22, mw = Math.min(cw - 44, 560);
  const items = CONVO.map((m) => ({ ...m }));
  if (st.sent) items.push({ me: true, t: st.sent, status: st.sentDone ? 'Sent 09:44' : 'Sending from Phone' });
  if (st.arrived > 0) items.push({ me: false, t: 'Got it, thank you! See you at seven.', time: '09:44', arriving: st.arrived });
  // measure heights from the bottom
  const hs = items.map((m) => wrap(ctx, m.t, mw * 0.72 - 28, 4, 400, 14).length * 19 + 16 + (m.time || m.status ? 22 : 4));
  let by = comY - 12 - hs.reduce((a, b) => a + b, 0);
  ctx.save(); ctx.beginPath(); ctx.rect(cx, py + 63, cw, comY - py - 64); ctx.clip();
  txt(ctx, 'Today', cx + cw / 2, by - 12, { w: 600, size: 12, color: c.ink2, align: 'center' });
  items.forEach((m, i) => {
    const rise = m.arriving != null ? Math.min(1, m.arriving) : 1;
    const dy = (1 - rise) * 12;
    const b = bubble(ctx, c, m.me ? mx + (cw - 44 - mw) + mw * 0.28 : mx, by + dy, mw * 0.72, m.t, m.me, { tail: true, alpha: rise });
    if (m.time || m.status) {
      ctx.save(); ctx.globalAlpha = rise;
      if (m.status && !st.sentDone) { spinner(ctx, b.x + b.w - measure(ctx, m.status, 400, 12) - 14, by + b.h + 12, 5, c.ink2, st.spin || 0.4); }
      txt(ctx, m.status || m.time, m.me ? b.x + b.w : b.x + 2, by + dy + b.h + 16, { size: 12, color: c.ink2, align: m.me ? 'right' : 'left' });
      ctx.restore();
    }
    by += hs[i];
  });
  ctx.restore();
  ctx.restore();
  return {};
}

// Calls: the incoming-call window, over the messages paper
function pcCall(ctx, c, W, H, st) {
  pcMessages(ctx, c, W, H, { arrived: 1 });
  const active = st.phase === 'active';
  const w = 380, h = active ? 176 : 142, x = W - w - 18, y = H - h - 18;
  floatCard(ctx, c, x, y, w, h, 14);
  // the phone, drawn, rocking
  ctx.save();
  const pcx = x + 36, pby = y + 82;
  // the in-call face (DESIGN faces: a call glyph in green and the duration on lifted glass)
  const inCall = (cx2, g) => {
    cx2.fillStyle = '#191A1D'; cx2.fillRect(g.x, g.y, g.w, g.h);
    icon(cx2, 'call', g.x + g.w / 2 - 6, g.y + g.h * 0.3, 12, '#8EE0B0', 2.2);
    txt(cx2, st.duration || '3:07', g.x + g.w / 2, g.y + g.h * 0.7, { w: 650, size: 9, color: '#F4F3EF', align: 'center' });
  };
  const ringingFace = (cx2, g) => {
    cx2.fillStyle = '#191A1D'; cx2.fillRect(g.x, g.y, g.w, g.h);
    icon(cx2, 'call', g.x + g.w / 2 - 6, g.y + g.h * 0.3, 12, '#FFFFFF', 2.2);
    txt(cx2, 'Call', g.x + g.w / 2, g.y + g.h * 0.7, { w: 650, size: 9, color: '#F4F3EF', align: 'center' });
  };
  drawPhone(ctx, c, pcx, pby, 64, { noShadow: true, rock: active ? 0 : (st.rock || 0), paintGlass: active ? inCall : ringingFace });
  ctx.restore();
  txt(ctx, active ? 'On a call · Phone · Personal SIM' : 'Incoming call · Phone · Personal SIM', x + 74, y + 30, { size: 12, color: c.ink2 });
  txt(ctx, 'Maya Okafor', x + 74, y + 55, { w: 680, size: 20, color: c.ink });
  txt(ctx, active ? (st.duration || '3:07') : '+1 555 0142', x + 74, y + 75, { size: 13.5, color: c.ink2 });
  if (active) {
    icon(ctx, 'popout', x + w - 34, y + 16, 16, c.ink2, 1.9);
    txt(ctx, 'Hear it on', x + 16, y + 113, { size: 13, color: c.ink2 });
    fillRR(ctx, x + 88, y + 92, 200, 34, 17, c.paper3);
    ctx.save(); ctx.shadowColor = 'rgba(0,0,0,0.12)'; ctx.shadowBlur = 6; ctx.shadowOffsetY = 1;
    fillRR(ctx, x + 91, y + 95, 94, 28, 14, c.paper); ctx.restore();
    icon(ctx, 'screen', x + 101, y + 101, 15, c.ink, 1.8); txt(ctx, 'This PC', x + 121, y + 114, { w: 600, size: 12.5, color: c.ink });
    icon(ctx, 'phone', x + 195, y + 101, 15, c.ink2, 1.8); txt(ctx, 'The phone', x + 214, y + 114, { w: 600, size: 12.5, color: c.ink2 });
    const bw = (w - 40) / 2;
    button(ctx, c, x + 16, y + h - 54, st.muted ? 'Unmute' : 'Mute', { kind: st.muted ? 'ink' : 'sunk', icon: 'mic', width: bw, h: 40, size: 14, isz: 16 });
    button(ctx, c, x + 24 + bw, y + h - 54, 'Hang up', { kind: 'danger', icon: 'hangup', width: bw, h: 40, size: 14, isz: 17 });
  } else {
    const gw = w - 32 - 16, u = gw / 3.3;
    button(ctx, c, x + 16, y + h - 54, 'Decline', { kind: 'danger', icon: 'hangup', width: u, h: 40, size: 14, isz: 17 });
    button(ctx, c, x + 24 + u, y + h - 54, st.silenced ? 'Silenced' : 'Silence', { kind: 'sunk', icon: 'bellOff', width: u, h: 40, size: 14, isz: 16 });
    button(ctx, c, x + 32 + 2 * u, y + h - 54, 'Answer', { kind: 'primary', icon: 'call', width: u * 1.3, h: 40, size: 14, isz: 16 });
  }
  return {};
}

// Media: the overview with "Playing on Phone"
function albumArt(ctx, x, y, s) {
  // a flat drawn picture: low sun over still water, in flat shapes
  ctx.save(); rr(ctx, x, y, s, s, s * 0.16); ctx.clip();
  ctx.fillStyle = '#E9B48A'; ctx.fillRect(x, y, s, s);
  ctx.fillStyle = '#F5D6A8'; ctx.beginPath(); ctx.arc(x + s * 0.62, y + s * 0.52, s * 0.2, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = '#3E5C7A'; ctx.fillRect(x, y + s * 0.6, s, s * 0.4);
  ctx.fillStyle = '#5B7895'; ctx.fillRect(x + s * 0.3, y + s * 0.68, s * 0.55, s * 0.03); ctx.fillRect(x + s * 0.42, y + s * 0.78, s * 0.36, s * 0.03);
  ctx.fillStyle = '#2B4560'; ctx.fillRect(x, y + s * 0.88, s, s * 0.12);
  ctx.restore();
}
function mediaCard(ctx, c, x, y, w, st) {
  const h = 186;
  card(ctx, c, x, y, w, h);
  txt(ctx, 'Playing on Phone', x + 16, y + 32, { w: 680, size: 17, color: c.ink });
  albumArt(ctx, x + 16, y + 46, 64);
  txt(ctx, 'Low Tide', x + 92, y + 66, { w: 650, size: 16, color: c.ink });
  txt(ctx, 'The Harbour Lights · Still Water', x + 92, y + 86, { size: 13, color: c.ink2, max: w - 108 });
  txt(ctx, 'Music', x + 92, y + 104, { size: 12, color: c.ink2 });
  const pos = st.position == null ? 0.31 : st.position, dur = 228;
  const tsec = Math.round(pos * dur), fmt = (s) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  txt(ctx, fmt(tsec), x + 16, y + 135, { size: 12, color: c.ink2 });
  const sx = x + 56, sl = w - 56 - 52;
  fillRR(ctx, sx, y + 129, sl, 4, 2, c.paper3);
  fillRR(ctx, sx, y + 129, sl * pos, 4, 2, c.accent);
  txt(ctx, fmt(dur), x + w - 16, y + 135, { size: 12, color: c.ink2, align: 'right' });
  icon(ctx, 'prev', x + 20, y + 150, 18, c.ink, 1.9);
  dot(ctx, x + 76, y + 159, 22, c.accent);
  icon(ctx, st.paused ? 'play' : 'pause', x + 66, y + 149, 20, c.onAccent, 2.2);
  icon(ctx, 'next', x + 112, y + 150, 18, c.ink, 1.9);
  icon(ctx, 'vol', x + w - 152, y + 150, 17, c.ink2, 1.8);
  fillRR(ctx, x + w - 128, y + 157, 112, 4, 2, c.paper3);
  fillRR(ctx, x + w - 128, y + 157, 112 * (st.volume == null ? 0.6 : st.volume), 4, 2, c.ink2);
  return h;
}
function pcMedia(ctx, c, W, H, st) {
  topBar(ctx, c, W, { papers: 'Overview', counts: { Messages: 1 } });
  deviceHead(ctx, c, {});
  ctx.fillStyle = c.desk; ctx.fillRect(0, 520, 640, H - 520); ctx.fillStyle = c.deskLip; ctx.fillRect(0, 520, 640, 1);
  drawPhone(ctx, c, 170, 540, 360, { face: phoneFace({ density: 'm', notes: [], count: 0, clip: { text: '14 Harbour Lane, flat 3', icon: 'copy' } }) });
  inviteCard(ctx, c, 330, 270, 280);
  const x = 652, w = 352;
  ctx.save(); rr(ctx, x - 4, 52, w + 8, H - 52, 0); ctx.clip();
  let y = 60;
  y += actionsCard(ctx, c, x, y, w, null) + 10;
  y += mediaCard(ctx, c, x, y, w, st) + 10;
  y += clipboardCard(ctx, c, x, y, w) + 10;
  filesCard(ctx, c, x, y, w);
  ctx.restore();
  return {};
}

// Files: flat painted thumbnails
const THUMBS = [
  (ctx, x, y, w, h) => { ctx.fillStyle = '#9FC3D9'; ctx.fillRect(x, y, w, h); ctx.fillStyle = '#F4C98A'; ctx.beginPath(); ctx.arc(x + w * 0.7, y + h * 0.4, h * 0.14, 0, 7); ctx.fill(); ctx.fillStyle = '#3F6E8C'; ctx.fillRect(x, y + h * 0.6, w, h * 0.4); ctx.fillStyle = '#F2EFE8'; ctx.beginPath(); ctx.moveTo(x + w * 0.25, y + h * 0.62); ctx.lineTo(x + w * 0.45, y + h * 0.62); ctx.lineTo(x + w * 0.42, y + h * 0.7); ctx.lineTo(x + w * 0.28, y + h * 0.7); ctx.fill(); ctx.fillRect(x + w * 0.34, y + h * 0.38, w * 0.015, h * 0.24); },
  (ctx, x, y, w, h) => { ctx.fillStyle = '#2E3F5C'; ctx.fillRect(x, y, w, h); ctx.fillStyle = '#E98A55'; ctx.beginPath(); ctx.arc(x + w * 0.5, y + h * 0.6, h * 0.22, 0, 7); ctx.fill(); ctx.fillStyle = '#1D2A40'; ctx.fillRect(x, y + h * 0.62, w, h * 0.38); ctx.fillStyle = '#E98A55'; ctx.fillRect(x + w * 0.38, y + h * 0.68, w * 0.24, h * 0.025); ctx.fillRect(x + w * 0.44, y + h * 0.76, w * 0.12, h * 0.025); },
  (ctx, x, y, w, h) => { ctx.fillStyle = '#DCE6EE'; ctx.fillRect(x, y, w, h); const cols = ['#C9785B', '#E5C07B', '#8FA9B8', '#D9A28A', '#6F8F7A']; for (let i = 0; i < 5; i++) { ctx.fillStyle = cols[i]; ctx.fillRect(x + i * w / 5, y + h * (0.25 + (i % 2) * 0.12), w / 5 + 1, h); ctx.fillStyle = 'rgba(255,255,255,0.55)'; for (let k = 0; k < 3; k++) ctx.fillRect(x + i * w / 5 + w * 0.05, y + h * (0.38 + (i % 2) * 0.12 + k * 0.16), w * 0.04, h * 0.07); } ctx.fillStyle = '#6E6A63'; ctx.fillRect(x, y + h * 0.88, w, h * 0.12); },
  (ctx, x, y, w, h) => { ctx.fillStyle = '#EDE6DA'; ctx.fillRect(x, y, w, h); ctx.fillStyle = '#4E7D5B'; for (const [dx, dy, r] of [[0.42, 0.38, 0.16], [0.58, 0.32, 0.15], [0.5, 0.22, 0.13], [0.36, 0.26, 0.11], [0.64, 0.45, 0.12]]) { ctx.beginPath(); ctx.ellipse(x + w * dx, y + h * dy, w * r * 0.6, h * r, 0, 0, 7); ctx.fill(); } ctx.fillStyle = '#B86B4B'; ctx.beginPath(); ctx.moveTo(x + w * 0.36, y + h * 0.56); ctx.lineTo(x + w * 0.64, y + h * 0.56); ctx.lineTo(x + w * 0.6, y + h * 0.86); ctx.lineTo(x + w * 0.4, y + h * 0.86); ctx.fill(); },
  (ctx, x, y, w, h) => { ctx.fillStyle = '#D7D3CB'; ctx.fillRect(x, y, w, h); ctx.fillStyle = '#FFFFFF'; ctx.fillRect(x + w * 0.24, y + h * 0.1, w * 0.52, h * 0.9); ctx.fillStyle = '#B9B4AA'; for (let i = 0; i < 7; i++) ctx.fillRect(x + w * 0.3, y + h * (0.2 + i * 0.09), w * (i % 3 === 2 ? 0.25 : 0.4), h * 0.025); ctx.fillStyle = '#2F5BFF'; ctx.fillRect(x + w * 0.3, y + h * 0.2, w * 0.2, h * 0.035); },
  (ctx, x, y, w, h) => { ctx.fillStyle = '#BFD4C4'; ctx.fillRect(x, y, w, h); ctx.fillStyle = '#7FA38A'; ctx.beginPath(); ctx.moveTo(x, y + h * 0.7); ctx.lineTo(x + w * 0.35, y + h * 0.35); ctx.lineTo(x + w * 0.7, y + h * 0.65); ctx.lineTo(x + w, y + h * 0.45); ctx.lineTo(x + w, y + h); ctx.lineTo(x, y + h); ctx.fill(); ctx.fillStyle = '#4F7660'; ctx.beginPath(); ctx.moveTo(x, y + h * 0.85); ctx.lineTo(x + w * 0.5, y + h * 0.6); ctx.lineTo(x + w, y + h * 0.82); ctx.lineTo(x + w, y + h); ctx.lineTo(x, y + h); ctx.fill(); },
  (ctx, x, y, w, h) => { ctx.fillStyle = '#F0E2C8'; ctx.fillRect(x, y, w, h); ctx.fillStyle = '#C8553D'; ctx.beginPath(); ctx.arc(x + w * 0.5, y + h * 0.52, h * 0.3, 0, 7); ctx.fill(); ctx.fillStyle = '#F0E2C8'; ctx.beginPath(); ctx.arc(x + w * 0.5, y + h * 0.52, h * 0.12, 0, 7); ctx.fill(); ctx.fillStyle = '#8E3B2A'; ctx.fillRect(x + w * 0.2, y + h * 0.86, w * 0.6, h * 0.04); },
];
const FILES = [
  { day: 'Today', items: [{ n: 'Harbour at dusk.jpg', m: '3.4 MB · 09:21', t: 1 }, { n: 'Boats in the bay.jpg', m: '2.9 MB · 08:58', t: 0 }, { n: 'Floor plan.pdf', m: '2.3 MB · 08:40', t: 4, doc: true }, { n: 'Kitchen fern.jpg', m: '2.1 MB · 08:12', t: 3 }] },
  { day: 'Yesterday', items: [{ n: 'Hill path.jpg', m: '3.0 MB · Yesterday', t: 5 }, { n: 'Old town street.jpg', m: '2.7 MB · Yesterday', t: 2 }, { n: 'Pottery class.mp4', m: '48 MB · Yesterday', t: 6, video: '0:42' }] },
];
function pcFiles(ctx, c, W, H, st) {
  topBar(ctx, c, W, { papers: 'Files', counts: { Messages: 1 }, xferCount: st.copying ? 1 : 0 });
  paperHead(ctx, c, {});
  rail(ctx, c, H, {});
  const px = 200, py = 100, pw = W - px - 20, ph = H - py - 16;
  fillRR(ctx, px, py, pw, ph, 16, c.paper);
  ctx.save(); rr(ctx, px, py, pw, ph, 16); ctx.clip();
  // toolbar
  let x = px + 16;
  icon(ctx, 'phone', x, py + 17, 16, c.ink2, 1.8); x += 20;
  ['Phone', 'Internal storage', 'Camera'].forEach((t, i, a) => {
    x += txt(ctx, t, x, py + 30, { w: i === a.length - 1 ? 620 : 560, size: 13.5, color: i === a.length - 1 ? c.ink : c.ink2 }) + 8;
    if (i < a.length - 1) { icon(ctx, 'chev', x, py + 19, 13, c.ink3, 2); x += 21; }
  });
  let tx = px + pw - 16;
  const aw = button(ctx, c, tx - 108, py + 9, 'Add files', { icon: 'upload', h: 32, size: 13, isz: 15, width: 108 }); tx -= aw + 8;
  fillRR(ctx, tx - 72, py + 9, 72, 32, 16, c.paper3);
  fillRR(ctx, tx - 69, py + 12, 33, 26, 13, c.paper);
  icon(ctx, 'grid', tx - 61, py + 17, 16, c.ink, 1.8); icon(ctx, 'listv', tx - 30, py + 17, 16, c.ink2, 1.8);
  tx -= 82;
  icon(ctx, 'sort', tx - 112, py + 17, 16, c.ink, 1.8);
  txt(ctx, 'Newest first', tx - 90, py + 30, { w: 600, size: 13, color: c.ink });
  ctx.fillStyle = c.line; ctx.fillRect(px, py + 50, pw, 1);
  // grid
  const cols = 5, gap = 10, gx = px + 14, gw = pw - 28, tw = (gw - gap * (cols - 1)) / cols, th = tw * 0.75;
  let y = py + 74, idx = 0;
  const sel = new Set(st.selected || []);
  FILES.forEach((g) => {
    txt(ctx, g.day, gx + 4, y, { w: 650, size: 13, color: c.ink2 });
    y += 10;
    g.items.forEach((f, i) => {
      const fx = gx + (i % cols) * (tw + gap), fy = y;
      const on = sel.has(idx);
      if (on) { fillRR(ctx, fx, fy, tw, th + 52, 14, c.accentSoft); strokeRR(ctx, fx, fy, tw, th + 52, 14, c.accent, 1.5); }
      ctx.save(); rr(ctx, fx + 6, fy + 6, tw - 12, th - 6, 10); ctx.clip();
      THUMBS[f.t](ctx, fx + 6, fy + 6, tw - 12, th - 6);
      ctx.restore();
      if (f.video) { const vw = measure(ctx, f.video, 600, 11.5) + 26; fillRR(ctx, fx + tw - vw - 12, fy + th - 26, vw, 20, 10, 'rgba(12,13,15,0.78)'); icon(ctx, 'play', fx + tw - vw - 6, fy + th - 22, 11, '#fff'); txt(ctx, f.video, fx + tw - vw + 8, fy + th - 12, { w: 600, size: 11.5, color: '#fff' }); }
      if (on) { dot(ctx, fx + 20, fy + 20, 10, c.accent); icon(ctx, 'check', fx + 13, fy + 13, 14, c.onAccent, 2.4); }
      txt(ctx, f.n, fx + 8, fy + th + 20, { w: 560, size: 13, color: c.ink, max: tw - 16 });
      txt(ctx, f.m, fx + 8, fy + th + 38, { size: 12, color: c.ink2, max: tw - 16 });
      idx++;
    });
    y += th + 52 + 24;
  });
  // selection bar
  if (sel.size && !st.copying) {
    const label = `${sel.size} selected`, size = sel.size === 1 ? '3.4 MB' : sel.size === 2 ? '6.3 MB' : '8.6 MB';
    const bw = 470, bx = px + (pw - bw) / 2, by = py + ph - 62 + (st.barDy || 0);
    ctx.save(); ctx.globalAlpha = st.barAlpha == null ? 1 : st.barAlpha;
    floatCard(ctx, c, bx, by, bw, 48, 24);
    const lw = txt(ctx, label, bx + 18, by + 29, { w: 700, size: 13.5, color: c.ink });
    txt(ctx, ` · ${size}`, bx + 18 + lw, by + 29, { size: 13.5, color: c.ink2 });
    const qx = bx + 160;
    if (sel.size === 1) { icon(ctx, 'eye', qx, by + 16, 16, c.ink2, 1.8); txt(ctx, 'Quick look', qx + 22, by + 29, { w: 600, size: 13, color: c.ink2 }); }
    button(ctx, c, bx + bw - 204, by + 8, st.copying ? 'Copying…' : 'Copy to this PC', { kind: 'primary', icon: 'down', h: 32, size: 13, isz: 15, width: 150 });
    icon(ctx, 'x', bx + bw - 40, by + 16, 16, c.ink, 2);
    ctx.restore();
  }
  ctx.restore();
  if (st.toast) toast(ctx, c, W, H, { tileIcon: st.toast.done ? 'check' : 'down', tileColor: st.toast.done ? c.live : c.accentInk, meta: 'Files from Phone', title: st.toast.done ? '3 files are in Downloads\\AxiHub' : 'Copying 3 files from Phone', text: st.toast.done ? 'Copied from your device. Transfers keeps a note of it.' : `${(8.6 * (st.toast.progress || 0)).toFixed(1)} of 8.6 MB · to Downloads\\AxiHub`, subColor: c.ink2, actions: st.toast.done ? ['Show in folder'] : null, alpha: st.toast.alpha });
  return {};
}

// ------------------------------------------------------------------ the phone's own screen (synthetic, neutral)
const APPS = [
  { l: 'Messages', g: 'msg', bg: '#4C6EF5' }, { l: 'Phone', g: 'call', bg: '#2F9E6A' }, { l: 'Camera', g: 'camera', bg: '#5C5F66' }, { l: 'Photos', g: 'image', bg: '#E07A5F' },
  { l: 'Notes', g: 'notes', bg: '#D9A441' }, { l: 'Music', g: 'note', bg: '#B5487A' }, { l: 'Files', g: 'folder', bg: '#3D8FB3' }, { l: 'Settings', g: 'settingsG', bg: '#767A82' },
];
const NOTES = [
  ['Groceries', 'Oat milk, lemons, rye bread, basil', 'Today'],
  ['Dinner at Sam’s', 'Saturday at seven, bring the lemon cake', 'Today'],
  ['Flat viewing', '14 Harbour Lane, flat 3 · Thursday 18:00', 'Yesterday'],
  ['Bike service', 'Front brake squeaks, ask about the chain', 'Mon'],
  ['Books to borrow', 'Three novels from Priya, return by June', 'Sun'],
  ['Garden', 'Repot the fern, water the basil daily', 'Sat'],
  ['Gift ideas', 'A scarf for Mum, a plant for Daniel', 'Fri'],
  ['Running', '5 km Tuesday, 8 km Saturday morning', 'Thu'],
  ['Kitchen shelf', 'Measure the alcove: 84 by 30 cm', 'Wed'],
  ['Weekend', 'Market in the morning, ferry at two', 'Tue'],
];
function statusBar(ctx, W, color) {
  txt(ctx, '09:41', 22, 26, { w: 600, size: 13, color });
  icon(ctx, 'signal', W - 86, 14, 14, color);
  icon(ctx, 'wifi', W - 66, 13, 15, color, 2.2);
  strokeRR(ctx, W - 44, 15, 22, 11, 3, color, 1.3);
  fillRR(ctx, W - 42, 17, 13, 7, 1.5, color);
  fillRR(ctx, W - 21.5, 18.5, 2, 4, 1, color);
}
function phoneLive(ctx, W, H, st) {
  if (st.app === 'notes') {
    ctx.fillStyle = '#FAF8F4'; ctx.fillRect(0, 0, W, H);
    statusBar(ctx, W, '#1B1B1A');
    txt(ctx, 'Notes', 22, 92, { w: 700, size: 30, color: '#1B1B1A', track: -0.02 });
    fillRR(ctx, 18, 108, W - 36, 40, 20, '#EEEBE4');
    icon(ctx, 'search', 32, 118, 18, '#6C6A64', 1.9);
    txt(ctx, 'Search your notes', 58, 133, { size: 14, color: '#6C6A64' });
    ctx.save(); ctx.beginPath(); ctx.rect(0, 160, W, H - 160); ctx.clip();
    const total = NOTES.length * 84, view = H - 190, off = (st.scroll || 0) * Math.max(0, total - view);
    NOTES.forEach((n, i) => {
      const y = 166 + i * 84 - off;
      if (y < 100 || y > H) return;
      fillRR(ctx, 16, y, W - 32, 74, 16, '#FFFFFF');
      txt(ctx, n[0], 32, y + 30, { w: 650, size: 15.5, color: '#1B1B1A' });
      txt(ctx, n[2], W - 32, y + 30, { size: 12, color: '#7A776F', align: 'right' });
      txt(ctx, n[1], 32, y + 53, { size: 13.5, color: '#5E5B54', max: W - 64 });
    });
    ctx.restore();
    dot(ctx, W - 52, H - 76, 28, '#2F6B5B');
    icon(ctx, 'plus', W - 64, H - 88, 24, '#FFFFFF', 2.4);
  } else {
    // a flat two-tone wallpaper: a deep blue field and a large sand-coloured sun
    ctx.fillStyle = '#1F3354'; ctx.fillRect(0, 0, W, H);
    ctx.fillStyle = '#D8B583'; ctx.beginPath(); ctx.arc(W * 0.66, H * 0.415, W * 0.36, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = '#2B4570'; ctx.fillRect(0, H * 0.5, W, H * 0.36);
    ctx.fillStyle = '#16263F'; ctx.fillRect(0, H * 0.86, W, H * 0.14);
    statusBar(ctx, W, '#FFFFFF');
    txt(ctx, '09:41', 24, 140, { w: 250, size: 78, color: '#FFFFFF', track: -0.02 });
    txt(ctx, 'Thursday, 12 March', 26, 170, { w: 600, size: 15, color: '#FFFFFF' });
    const s = 56, gx = 26, gw = (W - 52) / 4;
    APPS.forEach((a, i) => {
      const cx = gx + (i % 4) * gw + gw / 2, y = 478 + Math.floor(i / 4) * 88;
      appTile(ctx, cx - s / 2, y, s, { bg: a.bg, glyph: a.g });
      txt(ctx, a.l, cx, y + s + 17, { w: 600, size: 11, color: '#FFFFFF', align: 'center' });
    });
    fillRR(ctx, 16, H - 112, W - 32, 82, 28, 'rgba(255,255,255,0.18)');
    [APPS[1], APPS[0], APPS[3], APPS[2]].forEach((a, i) => appTile(ctx, 16 + (W - 32) / 4 * i + ((W - 32) / 4 - s) / 2, H - 99, s, { bg: a.bg, glyph: a.g }));
  }
  fillRR(ctx, W / 2 - 54, H - 14, 108, 4, 2, st.app === 'notes' ? '#1B1B1A' : '#FFFFFF');
  if (st.press) {
    const p = st.press;
    ctx.fillStyle = st.app === 'notes' ? 'rgba(27,27,26,0.14)' : 'rgba(255,255,255,0.32)';
    ctx.beginPath(); ctx.arc(p.x, p.y, p.r || 26, 0, Math.PI * 2); ctx.fill();
  }
}

// ------------------------------------------------------------------ tablet screens (Android app)
function androidStatus(ctx, c, W) {
  txt(ctx, '09:41', 20, 20, { w: 600, size: 13, color: c.ink });
  icon(ctx, 'signal', W - 96, 8, 13, c.ink);
  icon(ctx, 'wifi', W - 78, 7, 14, c.ink, 2.2);
  txt(ctx, '88%', W - 20, 20, { w: 600, size: 13, color: c.ink, align: 'right' });
}
function tabletViewer(ctx, c, W, H, st, scale) {
  ctx.fillStyle = c.wall; ctx.fillRect(0, 0, W, H);
  androidStatus(ctx, c, W);
  icon(ctx, 'arrowLeft', 18, 40, 22, c.ink, 2);
  txt(ctx, "Phone's screen", 56, 59, { w: 700, size: 22, color: c.ink, track: -0.02 });
  const sw2 = button(ctx, c, W - 108, 32, 'Stop', { icon: 'x', h: 40, size: 14, isz: 16, width: 92 });
  const chip = 'Basic view · touch only', cwid = measure(ctx, chip, 600, 13) + 44;
  fillRR(ctx, W - 108 - sw2 * 0 - cwid - 10, 32, cwid, 40, 20, c.paper3);
  icon(ctx, 'touch', W - 108 - cwid - 10 + 14, 43, 17, c.ink2, 1.8);
  txt(ctx, chip, W - 108 - cwid - 10 + 36, 57, { w: 600, size: 13, color: c.ink2 });
  ctx.fillStyle = c.desk; ctx.fillRect(0, H - 54, W, 54); ctx.fillStyle = c.deskLip; ctx.fillRect(0, H - 54, W, 1);
  const g = drawPhone(ctx, c, 300, H - 38, 540, { live: st.live || null, face: st.live ? null : { mode: 'idle', density: 'l', battery: 64, network: 'Home Wi-Fi' } });
  const x = 520, w = 320, y = 210, h = 240;
  card(ctx, c, x, y, w, h);
  icon(ctx, 'touch', x + 20, y + 22, 18, c.ink, 1.8);
  const lw = txt(ctx, 'Touch it like the phone.', x + 46, y + 37, { w: 650, size: 14, color: c.ink });
  txt(ctx, 'Swipe to scroll;', x + 46 + lw + 5, y + 37, { size: 14, color: c.ink2 });
  txt(ctx, 'typing goes into the field you tap.', x + 46, y + 57, { size: 14, color: c.ink2 });
  txt(ctx, "The phone's buttons", x + 20, y + 90, { w: 600, size: 12.5, color: c.ink2 });
  [['navback', 0, 0], ['navhome', 1, 0], ['navrec', 2, 0], ['voldown', 0, 1], ['volup', 1, 1]].forEach(([n, i, r]) => iconBtn(ctx, c, x + 20 + i * 58, y + 102 + r * 58, 50, n, { bg: c.paper2, isz: 20 }));
  para(ctx, 'Protected apps, such as banking and video, show black here.', x + 20, y + 222, w - 40, 18, { size: 12.5, color: c.ink2, lines: 2 });
  return { slot: { x: g.x * scale, y: g.y * scale, w: g.w * scale, h: g.h * scale, r: g.r * scale } };
}
function tabletHome(ctx, c, W, H, st) {
  ctx.fillStyle = c.wall; ctx.fillRect(0, 0, W, H);
  androidStatus(ctx, c, W);
  icon(ctx, 'hub', 18, 38, 22, c.ink, 1.6);
  txt(ctx, 'AxiHub', 48, 55, { w: 650, size: 16, color: c.ink });
  icon(ctx, 'gear', W - 42, 38, 22, c.ink, 1.75);
  txt(ctx, 'Your devices', 24, 106, { w: 700, size: 30, color: c.ink, track: -0.025 });
  txt(ctx, 'Study PC is awake · Laptop is asleep', 24, 132, { size: 14, color: c.ink2 });
  // the desk strip
  const top = 288;
  ctx.fillStyle = c.desk; ctx.fillRect(0, top, W, H - top); ctx.fillStyle = c.deskLip; ctx.fillRect(0, top, W, 1);
  const by = top + 12;
  drawTablet(ctx, c, 112, by, 106, { face: { mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 88, charging: true } });
  drawPhone(ctx, c, 272, by, 136, { face: { mode: 'idle', density: 'm', battery: 64, notes: st.notes ? [{ initials: 'MO', title: 'Maya Okafor' }] : [], count: (st.notes || []).length } });
  drawDesktop(ctx, c, 450, by, 172, { face: { mode: 'awake', network: 'Home Wi-Fi', em: 12 } });
  drawLaptop(ctx, c, 680, by, 128, { face: { mode: 'asleep', since: '19:12', battery: 31, em: 10 } });
  [['This tablet', 112, ''], ['Phone', 272, '64%'], ['Study PC', 450, 'Awake'], ['Laptop', 680, 'Asleep']].forEach(([n, x, s]) => {
    txt(ctx, n, x, by + 26, { w: 650, size: 14.5, color: c.ink, align: 'center' });
    if (s) txt(ctx, s, x, by + 44, { size: 12.5, color: c.ink2, align: 'center' });
  });
  // footprint
  ctx.strokeStyle = c.ink3; ctx.setLineDash([4, 4]); ctx.lineWidth = 1.2;
  ctx.beginPath(); ctx.ellipse(860, by - 10, 46, 14, 0, 0, Math.PI * 2); ctx.stroke(); ctx.setLineDash([]);
  icon(ctx, 'plus', 850, by - 20, 20, c.ink2, 2);
  txt(ctx, 'Add a device', 860, by + 26, { size: 12.5, color: c.ink2, align: 'center' });
  // two columns of paper
  const cy = by + 74, colW = (W - 24 * 2 - 20) / 2;
  const notes = st.notes || [{ initials: 'MO', app: 'Message', time: '09:42', title: 'Maya Okafor', text: 'Can you send me the address again? I left it on my desk.' }];
  const sub = `${notes.length} ${notes.length === 1 ? 'notification' : 'notifications'}`;
  const tw = txt(ctx, 'On Phone now', 24, cy, { w: 680, size: 18, color: c.ink });
  txt(ctx, sub, 24 + tw + 8, cy - 1, { size: 12.5, color: c.ink2 });
  txt(ctx, 'Open', 24 + colW, cy - 1, { w: 650, size: 14, color: c.accentInk, align: 'right' });
  let ny = cy + 14;
  notes.slice(0, 2).forEach((n, i) => {
    const hi = st.hiFirst && i === 0;
    fillRR(ctx, 24, ny, colW, 84, 18, hi ? c.accentSoft : c.paper);
    if (n.initials) avatar(ctx, c, 40, ny + 16, 34, n.initials); else appTile(ctx, 40, ny + 16, 34, n.tile);
    txt(ctx, `${n.app} · ${n.time}`, 88, ny + 28, { size: 12, color: c.ink2 });
    txt(ctx, n.title, 88, ny + 48, { w: 650, size: 14.5, color: c.ink });
    txt(ctx, n.text, 88, ny + 68, { size: 13.5, color: c.ink, max: colW - 84 });
    ny += 92;
  });
  const jx = 24 + colW + 20;
  txt(ctx, 'Just now', jx, cy, { w: 680, size: 18, color: c.ink });
  fillRR(ctx, jx, cy + 14, colW, 132, 18, c.paper);
  [['copy', '14 Harbour Lane, flat 3', 'Copied on Study PC · 09:41', 'Copy'], ['image', 'Harbour at dusk.jpg', 'From Study PC · 09:45 · 3.4 MB', 'Open']].forEach(([ic, t, s, b], i) => {
    const ry = cy + 14 + i * 66;
    if (i) { ctx.fillStyle = c.line; ctx.fillRect(jx + 16, ry, colW - 32, 1); }
    fillRR(ctx, jx + 16, ry + 15, 36, 36, 10, c.paper2);
    icon(ctx, ic, jx + 25, ry + 24, 18, c.ink2, 1.8);
    txt(ctx, t, jx + 64, ry + 31, { w: 620, size: 14, color: c.ink, max: colW - 160 });
    txt(ctx, s, jx + 64, ry + 50, { size: 12, color: c.ink2, max: colW - 160 });
    button(ctx, c, jx + colW - 84, ry + 17, b, { kind: 'sunk', h: 34, size: 13.5, width: 68 });
  });
  return {};
}

// ------------------------------------------------------------------ entry point
const KIND = { 'pc-pair': 'pc', 'pc-device': 'pc', 'pc-mirror': 'pc', 'pc-messages': 'pc', 'pc-call': 'pc', 'pc-media': 'pc', 'pc-files': 'pc', 'phone-live': 'phone', 'tablet-viewer': 'tablet', 'tablet-home': 'tablet' };
const PAINT = { 'pc-pair': pcPair, 'pc-device': pcDevice, 'pc-mirror': pcMirror, 'pc-messages': pcMessages, 'pc-call': pcCall, 'pc-media': pcMedia, 'pc-files': pcFiles, 'tablet-viewer': tabletViewer, 'tablet-home': tabletHome };

export function paintScreen(canvas, id, state = {}, theme = 'light') {
  const kind = KIND[id];
  if (!kind) throw new Error(`Unknown screen: ${id}`);
  const [W, H] = SIZES[kind];
  const scale = canvas.width / W;
  const ctx = canvas.getContext('2d');
  const c = TOKENS[theme === 'dark' ? 'dark' : 'light'];
  ctx.save();
  ctx.setTransform(scale, 0, 0, scale, 0, 0);
  ctx.letterSpacing = '0px';
  ctx.textBaseline = 'alphabetic';
  let out = {};
  if (kind === 'phone') {
    ctx.clearRect(0, 0, W, H);
    phoneLive(ctx, W, H, state);
  } else {
    ctx.fillStyle = c.wall; ctx.fillRect(0, 0, W, H);
    out = PAINT[id](ctx, c, W, H, state, scale) || {};
  }
  ctx.restore();
  return out;
}
