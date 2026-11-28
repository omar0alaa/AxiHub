// AxiHub website: device faces, painted on a 2D canvas.
// A face is what AxiHub shows on a device's glass when there is no live picture of its screen: dark glass
// carrying only data AxiHub really has (battery, network, unread items, the last copy, a transfer).
// This is a faithful port of the app's face layouts (design/tabletop/js/devices.js, css/desk.css) to canvas,
// so the same face can be a WebGL texture or a plain <canvas> in the page.

const circ = (cx, cy, r) => `M${cx - r} ${cy}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`;

// 24-unit icons, 2 px round strokes (the app's set). `f` lists sub-paths that are filled instead.
export const ICONS = {
  bolt: { s: '', f: 'M13 2 5 13h6l-1 9 8-11h-6z' },
  moon: { s: 'M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z' },
  wifi: { s: 'M2 8.8a15 15 0 0 1 20 0M5.2 12.3a10.5 10.5 0 0 1 13.6 0M8.5 15.7a6 6 0 0 1 7 0', f: circ(12, 19.2, 1.2) },
  copy: { s: 'M10.5 8h7A2.5 2.5 0 0 1 20 10.5v7a2.5 2.5 0 0 1-2.5 2.5h-7A2.5 2.5 0 0 1 8 17.5v-7A2.5 2.5 0 0 1 10.5 8zM16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2' },
  link: { s: 'M10 14a4.5 4.5 0 0 0 6.4 0l3-3a4.5 4.5 0 0 0-6.4-6.4l-1 1M14 10a4.5 4.5 0 0 0-6.4 0l-3 3a4.5 4.5 0 0 0 6.4 6.4l1-1' },
  image: { s: 'M6 4.5h12A2.5 2.5 0 0 1 20.5 7v10a2.5 2.5 0 0 1-2.5 2.5H6A2.5 2.5 0 0 1 3.5 17V7A2.5 2.5 0 0 1 6 4.5z' + circ(9, 10, 1.8) + 'M20 16l-4.5-4.5L8 19' },
  down: { s: 'M12 4v11M7 10.5l5 5 5-5M5 20h14' },
  check: { s: 'm5 12.5 4.5 4.5L19 7.5' },
  bell: { s: 'M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15zM10 20.5a2 2 0 0 0 4 0' },
  call: { s: 'M5 4.5h3.2l1.6 4-2 1.3a10 10 0 0 0 4.4 4.4l1.3-2 4 1.6V17a2 2 0 0 1-2 2A14.5 14.5 0 0 1 3 6.5a2 2 0 0 1 2-2z' },
  hub: { s: 'M12 4.6 19.4 12 12 19.4 4.6 12z', f: circ(12, 4.6, 2.3) + circ(19.4, 12, 2.3) + circ(12, 19.4, 2.3) + circ(4.6, 12, 2.3) },
  msg: { s: 'M4.5 5.5h15a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H10l-4.5 3.5V16.5h-1a1 1 0 0 1-1-1v-9a1 1 0 0 1 1-1z' },
  note: { s: 'M9 18V6l10-2v12' + circ(6.5, 18, 2.5) + circ(16.5, 16, 2.5) },
  screen: { s: 'M5 4.5h14A1.5 1.5 0 0 1 20.5 6v9a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 15V6A1.5 1.5 0 0 1 5 4.5zM8.5 20h7M12 16.5V20' },
};
const P2D = {};
function icon(ctx, name, x, y, size, color, lw = 2) {
  const ic = ICONS[name];
  if (!ic) return;
  if (!P2D[name]) P2D[name] = { s: ic.s ? new Path2D(ic.s) : null, f: ic.f ? new Path2D(ic.f) : null };
  ctx.save();
  ctx.translate(x, y);
  ctx.scale(size / 24, size / 24);
  ctx.strokeStyle = color; ctx.fillStyle = color;
  ctx.lineWidth = lw; ctx.lineCap = 'round'; ctx.lineJoin = 'round';
  if (P2D[name].s) ctx.stroke(P2D[name].s);
  if (P2D[name].f) ctx.fill(P2D[name].f);
  ctx.restore();
}

const FONT = '"Bricolage Grotesque", "Segoe UI", Roboto, system-ui, sans-serif';
const INK = '#F4F3EF', INK2 = 'rgba(244,243,239,.70)', INK3 = 'rgba(244,243,239,.54)';
const font = (ctx, w, px) => { ctx.font = `${w} ${px}px ${FONT}`; };

function ellipsize(ctx, text, max) {
  if (ctx.measureText(text).width <= max) return text;
  let lo = 0, hi = text.length;
  while (lo < hi) { const m = (lo + hi + 1) >> 1; if (ctx.measureText(text.slice(0, m) + '…').width <= max) lo = m; else hi = m - 1; }
  return text.slice(0, lo).trimEnd() + '…';
}
function wrap(ctx, text, max, lines) {
  const words = text.split(' '), out = [];
  let cur = '';
  for (let i = 0; i < words.length; i++) {
    const t = cur ? cur + ' ' + words[i] : words[i];
    if (ctx.measureText(t).width <= max) { cur = t; continue; }
    if (out.length === lines - 1) { out.push(ellipsize(ctx, words.slice(i).length ? cur + ' ' + words.slice(i).join(' ') : cur, max)); return out; }
    out.push(cur); cur = words[i];
  }
  if (cur) out.push(cur);
  return out.slice(0, lines);
}
function rrect(ctx, x, y, w, h, r) {
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, r);
}

// The glass itself: near-black, with the faint diagonal reflection of dark glass.
function glass(ctx, W, H, f) {
  ctx.fillStyle = f.tint || '#0C0D0F';
  ctx.fillRect(0, 0, W, H);
  if (f.over) { ctx.fillStyle = 'rgba(143,166,255,.20)'; ctx.fillRect(0, 0, W, H); }
}
function glare(ctx, W, H, strong) {
  // linear-gradient(118deg, transparent 38%, rgba(255,255,255,.05) 38% 52%, transparent 52%)
  const a = (118 - 90) * Math.PI / 180;
  const dx = Math.cos(a), dy = Math.sin(a);
  const len = Math.abs(W * dx) + Math.abs(H * dy);
  const cx = W / 2, cy = H / 2;
  const x0 = cx - dx * len / 2, y0 = cy - dy * len / 2, x1 = cx + dx * len / 2, y1 = cy + dy * len / 2;
  const g = ctx.createLinearGradient(x0, y0, x1, y1);
  const c = strong ? 'rgba(255,255,255,.085)' : 'rgba(255,255,255,.03)';
  const s0 = strong ? .36 : .38, s1 = strong ? .54 : .52;
  g.addColorStop(0, 'rgba(255,255,255,0)'); g.addColorStop(s0 - .0001, 'rgba(255,255,255,0)');
  g.addColorStop(s0, c); g.addColorStop(s1, c);
  g.addColorStop(s1 + .0001, 'rgba(255,255,255,0)'); g.addColorStop(1, 'rgba(255,255,255,0)');
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, W, H);
}

function battery(ctx, x, y, em, f, big) {
  // the number, the % sign in ink-2, a bolt when charging. y is the baseline.
  const n = String(f.battery);
  const size = em * (f.density === 'm' ? 3.2 : big ? 4.4 : 2.3);
  font(ctx, big && f.density !== 'm' ? 300 : 400, size);
  ctx.letterSpacing = `${-0.02 * size}px`;
  ctx.fillStyle = f.battery <= 15 ? '#FF8A73' : INK;
  ctx.fillText(n, x, y);
  const w = ctx.measureText(n).width;
  ctx.letterSpacing = '0px';
  font(ctx, 400, em * 1.05);
  ctx.fillStyle = INK2;
  ctx.fillText('%', x + w + em * .08, y);
  const pw = ctx.measureText('%').width;
  if (f.charging) icon(ctx, 'bolt', x + w + pw + em * .3, y - em * 1.15, em * .9, INK);
  return w;
}

function tile(ctx, x, y, s, n) {
  // A person (a text) is a round initials avatar; an app is a rounded tile in its colour.
  ctx.save();
  ctx.fillStyle = '#0C0D0F';
  if (n.initials) {
    ctx.beginPath(); ctx.arc(x + s / 2, y + s / 2, s / 2 + s * .06, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = '#3A3B40';
    ctx.beginPath(); ctx.arc(x + s / 2, y + s / 2, s / 2, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = INK;
    font(ctx, 650, s * .42);
    ctx.letterSpacing = `${-0.03 * s * .42}px`;
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
    ctx.fillText(n.initials, x + s / 2, y + s / 2 + s * .02);
  } else {
    rrect(ctx, x - s * .06, y - s * .06, s * 1.12, s * 1.12, s * .27); ctx.fill();
    ctx.fillStyle = n.bg || '#4A6CF0';
    rrect(ctx, x, y, s, s, s * .23); ctx.fill();
    ctx.fillStyle = n.fg || '#fff';
    font(ctx, 700, s * .5);
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
    ctx.fillText(n.mono || '?', x + s / 2, y + s / 2 + s * .03);
  }
  ctx.restore();
}

function clipChip(ctx, x, y, w, em, clip) {
  const h = em * 2.2;
  ctx.fillStyle = clip.fresh ? 'rgba(143,166,255,.22)' : 'rgba(255,255,255,.08)';
  rrect(ctx, x, y, w, h, em * .7); ctx.fill();
  icon(ctx, clip.icon || 'copy', x + em * .7, y + (h - em * 1.1) / 2, em * 1.1, clip.fresh ? INK : INK2);
  font(ctx, 500, em);
  ctx.fillStyle = clip.fresh ? INK : INK2;
  ctx.textBaseline = 'middle';
  ctx.fillText(ellipsize(ctx, clip.text, w - em * 2.6), x + em * 2.2, y + h / 2 + em * .04);
  ctx.textBaseline = 'alphabetic';
  return h;
}

function centered(ctx, W, H, em, iconName, word, sub, opts = {}) {
  const isz = em * (opts.iconScale || 1.8);
  const lines = [word, sub].filter(Boolean);
  const total = isz + em * .45 + lines.length * em * 1.35 + (opts.bar != null ? em * .9 : 0);
  let y = (H - total) / 2;
  icon(ctx, iconName, W / 2 - isz / 2, y, isz, opts.iconColor || opts.color || INK, opts.lw || 2);
  y += isz + em * .45 + em;
  ctx.textAlign = 'center';
  if (word) { font(ctx, 620, em * 1.08); ctx.fillStyle = opts.color || INK; ctx.fillText(ellipsize(ctx, word, W * .9), W / 2, y); y += em * 1.35; }
  if (sub) { font(ctx, 400, em * .92); ctx.fillStyle = opts.subColor || INK2; ctx.fillText(ellipsize(ctx, sub, W * .86), W / 2, y); y += em * 1.35; }
  if (opts.bar != null) {
    const bw = W * .5, bx = (W - bw) / 2, by = y - em * .3;
    ctx.fillStyle = 'rgba(255,255,255,.16)'; rrect(ctx, bx, by, bw, em * .22, em * .11); ctx.fill();
    ctx.fillStyle = INK; rrect(ctx, bx, by, Math.max(em * .22, bw * opts.bar), em * .22, em * .11); ctx.fill();
  }
  ctx.textAlign = 'left';
}

function notesList(ctx, x, y, w, em, notes, max, withText) {
  const s = em * 1.65 * .9;
  for (const n of notes.slice(0, max)) {
    tile(ctx, x, y, s, n);
    const tx = x + s + em * .55, tw = w - s - em * .55;
    font(ctx, 600, em);
    ctx.fillStyle = INK;
    ctx.fillText(ellipsize(ctx, n.title, tw), tx, y + em * .95);
    let h = Math.max(s, em * 1.2);
    if (withText && n.text) {
      font(ctx, 400, em);
      ctx.fillStyle = INK2;
      const ls = wrap(ctx, n.text, tw, 2);
      ls.forEach((l, i) => ctx.fillText(l, tx, y + em * (2.25 + i * 1.2)));
      h = Math.max(h, em * (1.2 + ls.length * 1.2 + .2));
    }
    y += h + em * (withText ? 1 : .7);
  }
  return y;
}

/**
 * Paint a face.
 * f.kind: 'phone' | 'tablet' | 'pc' | 'laptop'
 * f.mode: 'idle' | 'self' | 'awake' | 'asleep' | 'drop' | 'receiving' | 'sent' | 'ringing' | 'call' | 'live'
 * f.battery, f.charging, f.network, f.notes [{initials|mono,bg, title, text}], f.clip {text, icon, fresh},
 * f.file, f.progress, f.who, f.since, f.wake (0..1 white flash over the glass)
 */
export function paintFace(canvas, f) {
  const ctx = canvas.getContext('2d');
  const W = canvas.width, H = canvas.height;
  const portrait = H > W * 1.15;
  const dm = f.density === 'm';
  const em = f.em || (portrait ? W / (dm ? 11.5 : 18.5) : Math.min(H / (dm ? 9 : 13.5), W / (dm ? 13 : 20)));
  ctx.save();
  ctx.clearRect(0, 0, W, H);
  ctx.textBaseline = 'alphabetic';
  ctx.textAlign = 'left';
  const mode = f.mode || 'idle';
  const tints = { ringing: '#191A1D', call: '#191A1D', incall: '#191A1D', popped: '#15171C', code: '#101114' };
  glass(ctx, W, H, { tint: tints[mode], over: f.over });

  if (mode === 'live') {
    // The device's real screen, streamed: drawn by screens.js into f.live (a canvas), letterboxed into the glass.
    if (f.live) ctx.drawImage(f.live, 0, 0, W, H);
  } else if (mode === 'asleep') {
    centered(ctx, W, H, em, 'moon', 'Asleep', f.since ? `since ${f.since}` : '', { color: INK3, subColor: INK3, iconScale: 1.5 });
    if (f.battery != null) { font(ctx, 400, em * .92); ctx.fillStyle = INK3; ctx.textAlign = 'center'; ctx.fillText(`${f.battery}% when last seen`, W / 2, H / 2 + em * 2.6); ctx.textAlign = 'left'; }
  } else if (mode === 'drop') {
    centered(ctx, W, H, em, 'down', f.over ? 'Release to send' : 'Drop to send', '', { iconScale: 1.7 });
  } else if (mode === 'receiving') {
    const p = Math.round((f.progress || 0) * 100);
    // the percentage, big, then the file name and a 4 px bar
    font(ctx, 300, em * 4.4);
    ctx.textAlign = 'center';
    const pw = ctx.measureText(String(p)).width;
    ctx.fillStyle = INK; ctx.fillText(String(p), W / 2 - em * .3, H / 2);
    font(ctx, 400, em * 1.05); ctx.fillStyle = INK2; ctx.textAlign = 'left'; ctx.fillText('%', W / 2 - em * .3 + pw / 2 + em * .08, H / 2);
    ctx.textAlign = 'center'; font(ctx, 400, em * .92); ctx.fillText(ellipsize(ctx, f.file || '', W * .8), W / 2, H / 2 + em * 1.7);
    const bw = W * .62, bx = (W - bw) / 2, by = H / 2 + em * 2.4;
    ctx.fillStyle = 'rgba(255,255,255,.16)'; rrect(ctx, bx, by, bw, em * .24, em * .12); ctx.fill();
    ctx.fillStyle = INK; rrect(ctx, bx, by, Math.max(em * .24, bw * (f.progress || 0)), em * .24, em * .12); ctx.fill();
    ctx.textAlign = 'left';
  } else if (mode === 'sent') {
    centered(ctx, W, H, em, 'check', f.self ? 'Received' : 'Sent', f.file || '', { iconColor: '#8EE0B0', lw: 2.4 });
  } else if (mode === 'ringing') {
    centered(ctx, W, H, em, 'bell', 'Ringing', portrait || H > em * 8 ? 'Loud, even on silent' : '', { iconScale: 2 });
  } else if (mode === 'incall') {
    centered(ctx, W, H, em, 'call', f.dur || '0:00', f.who || 'On a call', { iconScale: 1.6, iconColor: '#8EE0B0' });
  } else if (mode === 'call') {
    centered(ctx, W, H, em, 'call', 'Incoming call', f.who || '', { iconScale: 1.9 });
  } else if (mode === 'code') {
    // Pairing: both screens show the same six digits (DESIGN.md 7.4), each in a fixed cell, a gap after the third.
    const digits = String(f.code || '000000');
    const size = Math.min(W / 5.4, H / 2.6);
    font(ctx, 400, Math.max(em * .92, size * .2)); ctx.fillStyle = INK2; ctx.textAlign = 'center';
    ctx.fillText(f.codeLabel || 'Pairing code', W / 2, H / 2 - size * .72);
    font(ctx, 700, size);
    const cell = size * .66, gap = size * .4, total = cell * 6 + gap;
    let x = W / 2 - total / 2 + cell / 2;
    for (let i = 0; i < 6; i++) {
      const rise = f.rise != null ? Math.min(1, Math.max(0, f.rise * 6 - i)) : 1;
      ctx.globalAlpha = rise;
      ctx.fillStyle = INK;
      ctx.fillText(digits[i], x, H / 2 + size * .36 + (1 - rise) * size * .25);
      x += cell + (i === 2 ? gap : 0);
    }
    ctx.globalAlpha = 1;
    if (f.matched) { icon(ctx, 'check', W / 2 - em * .7, H / 2 + size * .62, em * 1.4, '#8EE0B0', 2.4); }
    ctx.textAlign = 'left';
  } else if (mode === 'self' || mode === 'awake') {
    // A computer: the mark, "This PC" or "Awake", and the last thing copied.
    const isz = em * 1.8;
    const hasClip = !!f.clip;
    const block = isz + em * 1.8 + (hasClip ? em * 3 : 0) + (mode === 'awake' && f.network ? em * 1.4 : 0);
    let y = (H - block) / 2;
    icon(ctx, 'hub', W / 2 - isz / 2, y, isz, INK);
    y += isz + em * 1.5;
    font(ctx, 620, em * 1.08); ctx.fillStyle = INK; ctx.textAlign = 'center';
    ctx.fillText(mode === 'self' ? (f.selfName || 'This PC') : 'Awake', W / 2, y);
    if (mode === 'awake' && f.network) { y += em * 1.4; font(ctx, 400, em * .92); ctx.fillStyle = INK2; ctx.fillText(f.network, W / 2, y); }
    ctx.textAlign = 'left';
    if (hasClip) {
      font(ctx, 500, em);
      const cw = Math.min(W * .78, ctx.measureText(f.clip.text).width + em * 3.6);
      clipChip(ctx, (W - cw) / 2, y + em * .9, cw, em, f.clip);
    }
  } else if (portrait) {
    // The glance, portrait: network, battery and count, notifications, the clipboard chip at the bottom.
    const pad = em * (dm ? 1 : 1.45), top = em * (dm ? 2.1 : 2.9);
    let y = top;
    if (f.network) { icon(ctx, 'wifi', pad, y - em * .95, em * 1.05, INK2); font(ctx, 400, em * .92); ctx.fillStyle = INK2; ctx.fillText(f.network, pad + em * 1.4, y); }
    y += H * (dm ? .08 : .1) + em * (dm ? 2.6 : 3.6);
    battery(ctx, pad, y, em, f, true);
    const notes = f.notes || [];
    if (notes.length) { y += em * 1.5; font(ctx, 620, em); ctx.fillStyle = INK; ctx.fillText(`${f.count || notes.length} new`, pad, y); }
    y += em * 1.4;
    notesList(ctx, pad, y, W - pad * 2, em, notes, dm ? 1 : (f.maxNotes || 3), !dm);
    if (f.clip) clipChip(ctx, pad, H - em * (dm ? 3.2 : 4), W - pad * 2, em, f.clip);
  } else {
    // The glance, landscape: battery on the left, notifications and the clipboard on the right.
    const pad = em * 1.5;
    if (f.network) { icon(ctx, 'wifi', pad, pad - em * .2, em * 1.05, INK2); font(ctx, 400, em * .92); ctx.fillStyle = INK2; ctx.fillText(f.network, pad + em * 1.4, pad + em * .7); }
    const by = H - pad - (f.charging ? em * 1.6 : 0);
    if (f.battery != null) battery(ctx, pad, by, em, f, true);
    if (f.charging) { font(ctx, 400, em * .92); ctx.fillStyle = INK2; ctx.fillText('Charging', pad, H - pad); }
    const cx = W * (dm ? .5 : .44), cw = W - cx - pad;
    const notes = f.notes || [];
    let bottom = H - pad;
    if (f.clip) { bottom -= em * 2.2; clipChip(ctx, cx, bottom, cw, em, f.clip); bottom -= em * .8; }
    if (notes.length) {
      const noText = f.noteText === false || dm;
      const per = noText ? em * 2.2 : em * 4.4;
      const n = Math.min(notes.length, dm ? 1 : (f.maxNotes || 2));
      const start = bottom - n * per;
      font(ctx, 620, em); ctx.fillStyle = INK; ctx.fillText(`${f.count || notes.length} new`, cx, start - em * .5);
      notesList(ctx, cx, start + em * .2, cw, em, notes, n, !noText);
    }
  }
  if (mode !== 'live') glare(ctx, W, H, mode === 'asleep');
  if (f.wake) { ctx.fillStyle = `rgba(255,255,255,${0.22 * f.wake})`; ctx.fillRect(0, 0, W, H); }
  if (f.dim) { ctx.fillStyle = `rgba(0,0,0,${f.dim})`; ctx.fillRect(0, 0, W, H); }
  ctx.restore();
}

export const fontsReady = () => (document.fonts && document.fonts.load
  ? Promise.all([document.fonts.load(`300 40px ${FONT}`), document.fonts.load(`620 20px ${FONT}`), document.fonts.load(`400 20px ${FONT}`)]).catch(() => {})
  : Promise.resolve());
