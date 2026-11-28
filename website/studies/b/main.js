// Study B: shelves. The sentence is the layout: set at poster size, each line standing on a shelf like the
// app's narrow-window layout, the devices standing in it like words. Scrolling rewrites the sentence.
import { createDevice } from '../shared/devices2d.js';
import { fontsReady } from '../shared/faces.js';
import { range, smooth, easeInOut, easeOut, springAt, springScrub, lerp, clamp, Follower, scrollProgress, applyQueryTheme, reduced } from '../shared/motion.js';

applyQueryTheme();
const q = new URLSearchParams(location.search);
const section = document.getElementById('story');
const box = document.querySelector('.sentence');
const heroUnder = document.querySelector('.under--hero');
const s2Under = document.querySelector('.under--s2');

// The two sentences. 'w' a word, 'p' punctuation that hugs the token before it, 'd' a device, 'br' a line break.
const S1 = [['w', 'Copy'], ['w', 'on'], ['d', 'pc'], ['br'], ['w', 'paste'], ['w', 'on'], ['d', 'phone'], ['p', '.']];
const S2 = [['w', 'Your'], ['d', 'phone'], ['w', 'buzzes.'], ['br'], ['w', 'Your'], ['d', 'tablet'], ['w', 'shows'], ['w', 'it.']];
const DEV_H = { pc: 1.0, phone: 1.12, tablet: 0.86 }; // in em of the sentence's type

const NOTE = { initials: 'MO', title: 'Maya Okafor', text: 'Running ten minutes late, save me a seat by the window' };
const CLIP = '14 Harbour Lane, flat 3';

let em = 0, devs = {}, L1 = null, L2 = null, shelves = [], slipClip = null, slipNote = null;
const words1 = [], words2 = [];

function mkWord(text) {
  const s = document.createElement('span');
  s.className = 'tok word';
  s.innerHTML = `${text}<i style="display:inline-block;width:0;height:0"></i>`;
  box.append(s);
  const r = s.getBoundingClientRect(), m = s.lastChild.getBoundingClientRect();
  return { el: s, w: r.width, ib: m.top - r.top };
}

// Lay a sentence out in normal flow (hidden) and read back where each token landed.
function measure(S) {
  const m = document.createElement('div');
  m.style.cssText = 'position:absolute;left:0;top:0;right:0;visibility:hidden;white-space:normal;';
  box.append(m);
  const marks = [];
  S.forEach((t, i) => {
    if (t[0] === 'br') { m.append(document.createElement('br')); return; }
    if (i > 0 && t[0] !== 'p' && S[i - 1][0] !== 'br') m.append(document.createTextNode(' '));
    const wrap = document.createElement('span');
    wrap.style.whiteSpace = 'nowrap';
    if (t[0] === 'd') {
      const d = devs[t[1]];
      const ph = document.createElement('span');
      ph.style.cssText = `display:inline-block;width:${d.w}px;height:${d.h}px;vertical-align:baseline;`;
      wrap.append(ph);
    } else wrap.append(document.createTextNode(t[1]));
    const mk = document.createElement('i');
    mk.style.cssText = 'display:inline-block;width:0;height:0;';
    wrap.append(mk);
    m.append(wrap);
    marks.push({ t, wrap, mk });
  });
  const o = m.getBoundingClientRect();
  const toks = marks.map(({ t, wrap, mk }) => {
    const r = wrap.getBoundingClientRect(), b = mk.getBoundingClientRect();
    return { kind: t[0], key: t[1], x: r.left - o.left, base: b.top - o.top };
  });
  m.remove();
  const lines = [];
  for (const tk of toks) {
    let ln = lines.find((l) => Math.abs(l.base - tk.base) < 4);
    if (!ln) { ln = { base: tk.base, x0: Infinity, x1: 0 }; lines.push(ln); }
    tk.line = lines.indexOf(ln);
  }
  return { toks, lines };
}

function build() {
  box.querySelectorAll('.tok, .shelf, .slip').forEach((n) => n.remove());
  em = parseFloat(getComputedStyle(box).fontSize);
  devs = {};
  for (const k of ['pc', 'phone', 'tablet']) {
    const d = createDevice(k, em * DEV_H[k] * (box.clientWidth < 600 ? 1.3 : 1));
    d.el.classList.add('tok', 'dev');
    box.append(d.el);
    devs[k] = d;
  }
  L1 = measure(S1); L2 = measure(S2);
  words1.length = 0; words2.length = 0;
  const attach = (L, arr) => L.toks.forEach((t) => {
    if (t.kind === 'd') { t.w = devs[t.key].w; t.h = devs[t.key].h; }
    else { const w = mkWord(t.key); Object.assign(w, t); arr.push(w); t.w = w.w; }
    const ln = L.lines[t.line]; ln.x0 = Math.min(ln.x0, t.x); ln.x1 = Math.max(ln.x1, t.x + t.w);
  });
  attach(L1, words1); attach(L2, words2);
  shelves = Array.from({ length: Math.max(L1.lines.length, L2.lines.length) }, () => { const s = document.createElement('div'); s.className = 'shelf'; s.innerHTML = '<i></i>'; box.prepend(s); return s; });
  slipClip = document.createElement('div');
  slipClip.className = 'slip';
  slipClip.innerHTML = `<span class="ic"><svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="8" y="8" width="12" height="12" rx="2.5"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/></svg></span><small>Copied on Study PC</small><b>${CLIP}</b>`;
  slipNote = document.createElement('div');
  slipNote.className = 'slip';
  slipNote.innerHTML = `<span class="av">MO</span><small>Message · Pixel phone · 09:42</small><b>${NOTE.title}: ${NOTE.text}</b>`;
  box.append(slipClip, slipNote);
  // Stand the hero's lede and buttons on the shelves' free right ends when there is room for them.
  const W = box.clientWidth;
  const room1 = W - L1.lines[0].x1, room2 = W - (L1.lines[1] ? L1.lines[1].x1 : W);
  const aw = heroUnder.querySelector('.actions').scrollWidth;
  const fits = L1.lines.length === 2 && W > 1000 && room1 > Math.min(25 * 19, W * 0.3) + 40 && room2 > aw + 32;
  heroUnder.classList.toggle('on-shelf', fits);
  const below = (L) => `calc(var(--top) + ${L.lines[L.lines.length - 1].base + em * 0.25}px + clamp(24px, 4vh, 44px))`;
  heroUnder.style.top = fits ? '' : below(L1);
  s2Under.style.top = below(L2);
  if (fits) { heroUnder.style.setProperty('--b1', `${L1.lines[0].base}px`); heroUnder.style.setProperty('--b2', `${L1.lines[1].base}px`); }
  paintAll(true);
}

const faces = { phoneClip: null, tabletNotes: [], wake: 1 };
function paintAll(force) {
  const k = JSON.stringify(faces);
  if (!force && k === paintAll.last) return;
  paintAll.last = k;
  const wk = faces.wake;
  devs.pc.paint({ kind: 'pc', mode: 'self', clip: { text: CLIP, icon: 'copy' }, wake: wk, density: 'm', em: devs.pc.canvas.width / 16 });
  devs.phone.paint({ kind: 'phone', mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 64, notes: faces.phoneNotes || [], clip: faces.phoneClip, wake: wk, em: devs.phone.canvas.width / 9.5 });
  devs.tablet.paint({ kind: 'tablet', mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 88, charging: true, notes: faces.tabletNotes, wake: wk, em: devs.tablet.canvas.height / 8 });
}

const pos = (el, x, y, o = 1, r = 0, s = 1) => {
  el.style.transform = `translate3d(${x.toFixed(2)}px, ${y.toFixed(2)}px, 0) rotate(${r.toFixed(3)}deg) scale(${s.toFixed(4)})`;
  el.style.opacity = o.toFixed(3);
};

// Where a token sits at a given scroll progress p, plus the load-in at time t.
function render(p, t) {
  const W = box.clientWidth;
  const intro = (i, delay = 0) => (INTRO ? springAt('bouncy', Math.max(0, t - delay - i * 0.05)) : 1);
  const out = (i) => easeInOut(range(p, 0.08 + i * 0.022, 0.26 + i * 0.022));
  const inn = (i) => easeOut(range(p, 0.24 + i * 0.03, 0.42 + i * 0.03));

  // Words of the first sentence slide off to the left along their shelf; the second sentence's slide in.
  words1.forEach((w, i) => {
    const a = intro(i, 0.15), e = out(i);
    const y = L1.lines[w.line].base - w.ib - (1 - a) * em * 0.45;
    pos(w.el, w.x - e * (w.x + w.w + 80), y, Math.min(1, a * 1.4) * (1 - e));
  });
  const order2 = (key) => L2.toks.findIndex((x) => x.key === key);
  words2.forEach((w) => {
    const e = inn(L2.toks.indexOf(L2.toks.find((x) => x.x === w.x && x.line === w.line)));
    pos(w.el, w.x + (1 - e) * (W - w.x + 40), L2.lines[w.line].base - w.ib, e);
  });

  // Devices. The PC leaves with the first sentence; the tablet arrives with the second; the phone hops
  // from the second shelf to the first, in an arc, and lands with the bouncy spring.
  const t1 = (k) => L1.toks.find((x) => x.key === k), t2 = (k) => L2.toks.find((x) => x.key === k);
  {
    const a = intro(2, 0.15), e = out(2), d = devs.pc, tk = t1('pc');
    pos(d.el, tk.x - e * (tk.x + d.w + 80), L1.lines[tk.line].base - d.h - (1 - a) * em * 0.7, Math.min(1, a * 1.6) * (1 - e));
  }
  {
    const d = devs.tablet, tk = t2('tablet'), e = inn(order2('tablet'));
    pos(d.el, tk.x + (1 - e) * (W - tk.x + 40), L2.lines[tk.line].base - d.h, e);
  }
  {
    const d = devs.phone, A = t1('phone'), B = t2('phone');
    const a = intro(6, 0.15);
    const u = range(p, 0.2, 0.42);
    const sp = springScrub('bouncy', u, 0.85);
    const x = lerp(A.x, B.x, easeInOut(u));
    const yA = L1.lines[A.line].base - d.h, yB = L2.lines[B.line].base - d.h;
    const lift = Math.sin(Math.min(1, u * 1.25) * Math.PI) * em * 0.32;
    let y = lerp(yA, yB, Math.min(1, sp)) - lift - (1 - a) * em * 0.7;
    y = Math.max(y, 72 - box.getBoundingClientRect().top); // never under the bar
    // the buzz: a short decaying shake when the notification arrives
    const bz = range(p, 0.52, 0.6);
    const shake = bz > 0 && bz < 1 ? Math.sin(bz * Math.PI * 10) * 3.2 * (1 - bz) : 0;
    pos(d.el, x + shake, y, Math.min(1, a * 1.6), shake * 0.6 + (u > 0 && u < 1 ? Math.sin(u * Math.PI) * -6 : 0));
  }

  // Shelves follow the lines they carry, from the first sentence's lines to the second's.
  const sh = easeInOut(range(p, 0.12, 0.42));
  const nl = Math.max(L1.lines.length, L2.lines.length);
  shelves.forEach((s, i) => {
    const a = L1.lines[i], b = L2.lines[i];
    if (!a && !b || i >= nl) { s.style.opacity = 0; return; }
    const A = a || b, B = b || a;
    const grow = INTRO ? easeOut(clamp((t - i * 0.1) / 0.9)) : 1;
    s.style.transform = `translate3d(0, ${lerp(A.base, B.base, sh)}px, 0) scaleX(${grow})`;
    s.style.opacity = (a ? 1 : sh) * (b ? 1 : 1 - sh);
  });

  // The copy, played once after the load: a slip rises from the PC's glass and lands on the phone.
  const pcS = devs.pc.screen, phS = devs.phone.screen;
  const pcT = t1('pc'), phT = t1('phone');
  const from = { x: pcT.x + pcS.x + pcS.w / 2 - 150, y: L1.lines[pcT.line].base - devs.pc.h + pcS.y + pcS.h * 0.45 - 30 };
  const to = { x: phT.x + phS.x + phS.w / 2 - 150, y: L1.lines[phT.line].base - devs.phone.h + phS.y + phS.h * 0.6 - 30 };
  const c = INTRO ? clamp((t - 1.5) / 1.2) : 1;
  if (c > 0 && c < 1 && p < 0.1) {
    const f = easeInOut(c), lift = Math.sin(f * Math.PI) * em * 0.5;
    const sink = range(c, 0.82, 1);
    pos(slipClip, lerp(from.x, to.x, f), lerp(from.y, to.y, f) - lift, Math.min(1, c * 5) * (1 - sink), Math.sin(f * Math.PI) * -4, lerp(0.9, 0.35, sink));
  } else slipClip.style.opacity = 0;
  faces.phoneClip = c >= 0.95 ? { text: CLIP, icon: 'copy', fresh: c < 1 || t < 4 } : null;

  // The notification: it leaves the phone (now on the first shelf) and lands on the tablet.
  const nB = t2('phone'), tbT = t2('tablet');
  const nf = { x: nB.x + phS.x + phS.w / 2 - 150, y: L2.lines[nB.line].base - devs.phone.h + phS.y + phS.h * 0.4 - 30 };
  const tbS = devs.tablet.screen;
  const nt = { x: tbT.x + tbS.x + tbS.w * 0.66 - 150, y: L2.lines[tbT.line].base - devs.tablet.h + tbS.y + tbS.h * 0.5 - 30 };
  const nu = range(p, 0.55, 0.76);
  if (nu > 0 && nu < 1) {
    const f = easeInOut(nu), sink = range(nu, 0.8, 1);
    pos(slipNote, lerp(nf.x, nt.x, f), lerp(nf.y, nt.y, f) - Math.sin(f * Math.PI) * em * 0.35, Math.min(1, nu * 6) * (1 - sink), Math.sin(f * Math.PI) * 3, lerp(0.92, 0.35, sink));
  } else slipNote.style.opacity = 0;
  faces.phoneNotes = p > 0.5 ? [NOTE] : [];
  faces.tabletNotes = nu >= 0.97 ? [NOTE] : [];
  paintAll();

  // Text under the sentence: the hero's, then the second sentence's.
  const ho = range(p, 0.04, 0.18);
  heroUnder.style.opacity = 1 - ho;
  heroUnder.style.transform = `translate3d(0, ${ho * -20}px, 0)`;
  heroUnder.style.visibility = ho >= 1 ? 'hidden' : 'visible';
  const si = easeOut(range(p, 0.42, 0.56));
  s2Under.style.opacity = si;
  s2Under.style.transform = `translate3d(0, ${(1 - si) * 20}px, 0)`;
}

const INTRO = reduced() || q.has('p') ? 0 : 1;
const follow = new Follower(0, 80);
let t0 = performance.now(), last = performance.now(), running = false, dirty = true;
function frame(now) {
  running = false;
  const dt = Math.min(0.05, (now - last) / 1000); last = now;
  const target = q.has('p') ? parseFloat(q.get('p')) : scrollProgress(section);
  const settled = follow.step(target, dt);
  const t = INTRO ? (now - t0) / 1000 : 9;
  if (INTRO && faces.wake > 0) faces.wake = Math.max(0, 1 - (t - 0.4) / 0.5);
  const busy = INTRO && t < 4.2;
  if (busy || !settled || dirty) { render(follow.v, t); dirty = false; }
  if (busy || !settled) kick();
}
function kick() { if (!running) { running = true; requestAnimationFrame(frame); } }
addEventListener('scroll', kick, { passive: true });
let rz = 0;
addEventListener('resize', () => { clearTimeout(rz); rz = setTimeout(() => { build(); dirty = true; kick(); }, 120); });

fontsReady().then(() => {
  build();
  if (!INTRO) faces.wake = 0;
  t0 = performance.now();
  kick();
});
