// The flat story: the same scenes as the 3D desk, seen straight on and drawn the way the app draws its
// devices (Study B's shelves). Used without WebGL, on low-power devices, with reduced motion, and while
// the 3D is loading. It reads the very same story state, so every face and screen matches the 3D.
import { createDevice } from '../lib/devices2d.js';
import '../lib/devices2d.css';
import { paintFace, fontsReady } from '../lib/faces.js';
import { paintScreen } from '../lib/screens.js';
import { story, LAYOUT } from '../three/story.js';
import { Follower, lerp, clamp } from '../lib/motion.js';

const K = 8; // px per world cm inside the flat world, before the flat camera's zoom
const H = { pc: 43, phone: 15.8 * 1.94 + 1.1, tablet: 17.2 * 1.54 + 1.1, laptop: 21.6 * 1.49 };
const GLASS_OFF = { pc: { x: 0, y: 25.4, z: 0.8 }, phone: { x: 0, y: 16.2, z: -2 }, tablet: { x: 0, y: 14, z: -1.6 } };

export function createFlat({ el, getProgress, theme, reduce, story: storyEl }) {
  el.innerHTML = '';
  const world = document.createElement('div');
  world.className = 'fl-world';
  el.append(world);
  const deskBand = document.createElement('div');
  deskBand.className = 'fl-desk';
  world.append(deskBand);

  // the plots' walls: a back wall behind each device and a low front wall before it
  const plots = LAYOUT.plots.map((pl, n) => {
    const back = document.createElement('div'); back.className = 'fl-wall fl-wall--back';
    const left = document.createElement('div'); left.className = 'fl-wall fl-wall--side';
    const right = document.createElement('div'); right.className = 'fl-wall fl-wall--side';
    const front = document.createElement('div'); front.className = 'fl-wall fl-wall--front';
    const w = LAYOUT.plotW[n] * K;
    Object.assign(back.style, { width: `${w}px`, height: `${LAYOUT.wallH * K}px`, left: `${pl[0] * K - w / 2}px`, bottom: '0px' });
    Object.assign(left.style, { width: `${2.6 * K}px`, height: `${LAYOUT.wallH * K}px`, left: `${pl[0] * K - w / 2}px`, bottom: '0px' });
    Object.assign(right.style, { width: `${2.6 * K}px`, height: `${LAYOUT.wallH * K}px`, left: `${pl[0] * K + w / 2 - 2.6 * K}px`, bottom: '0px' });
    Object.assign(front.style, { width: `${w}px`, height: `${LAYOUT.frontH * K}px`, left: `${pl[0] * K - w / 2}px`, bottom: `${-3 * K}px` });
    world.append(back, left, right);
    return { back, left, right, front };
  });

  const dev = {
    pc: createDevice('pc', H.pc * K, { tag: 'div', canvasPx: 1536 }),
    phone: createDevice('phone', H.phone * K, { tag: 'div', canvasPx: 540 }),
    tablet: createDevice('tablet', H.tablet * K, { tag: 'div', canvasPx: 1024 }),
    laptop: createDevice('laptop', H.laptop * K, { tag: 'div' }),
  };
  dev.laptop.el.classList.add('dv--ghost');
  for (const [k, d] of Object.entries(dev)) { d.el.classList.add('fl-dev', `fl-${k}`); world.append(d.el); d.key = ''; }
  for (const P of plots) world.append(P.front);

  // the links between paired devices, drawn as arches
  const svgNS = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(svgNS, 'svg');
  svg.setAttribute('class', 'fl-arches');
  const paths = [0, 1, 2].map(() => { const p = document.createElementNS(svgNS, 'path'); svg.append(p); return p; });
  const nodes = [0, 1, 2].map(() => { const c = document.createElementNS(svgNS, 'circle'); c.setAttribute('r', '9'); svg.append(c); return c; });
  world.append(svg);

  // slips: the copied address, two notifications, the carried photo
  const mk = (html, cls) => { const s = document.createElement('div'); s.className = `fl-slip ${cls}`; s.innerHTML = html; world.append(s); return s; };
  const slips = [
    mk('<span class="fl-ic"><svg viewBox="0 0 24 24"><rect x="8" y="8" width="12" height="12" rx="2.5"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/></svg></span><small>Copied on Study PC · 09:41</small><b>14 Harbour Lane, flat 3</b>', 'fl-slip--clip'),
    mk('<span class="fl-av">MO</span><small>Message · Phone · 09:42</small><b>Maya Okafor</b><i>Running ten minutes late, save me a seat by the window</i>', 'fl-slip--note'),
    mk('<span class="fl-av">MO</span><small>Message · Phone · 09:42</small><b>Maya Okafor</b><i>Running ten minutes late, save me a seat by the window</i>', 'fl-slip--note'),
    mk('<span class="fl-photo" aria-hidden="true"></span><b>Harbour at dusk.jpg</b><small>4.2 MB · Photo</small>', 'fl-slip--file'),
  ];
  const tags = {};
  for (const [id, t, s] of [['plot0', 'Your PC', 'Windows'], ['plot1', 'Your phone', 'Android, any brand'], ['plot2', 'Your tablet', 'another maker again'], ['laptop', 'Laptop', 'Linux, next']]) {
    const d = document.createElement('div'); d.className = 'fl-tag'; d.innerHTML = `<b>${t}</b>${s}`; world.append(d); tags[id] = d;
  }

  const live = document.createElement('canvas'); live.width = 540; live.height = 1178;
  let th = theme();
  function paint(d, spec) {
    const key = JSON.stringify(spec, (k, v) => (typeof v === 'number' ? Math.round(v * 100) / 100 : v)) + th;
    if (key === d.key) return;
    d.key = key;
    if (spec.screen) {
      const st = { ...spec.state }; if (st.live === true) st.live = live;
      paintScreen(d.canvas, spec.screen, st, th);
    } else {
      const f = { ...spec.face }; if (f.live === true) f.live = live;
      // faces were tuned for the 3D textures' sizes; scale their type to this canvas
      if (f.em) f.em = f.em * d.canvas.width / (f.kind === 'pc' ? 2048 : f.kind === 'phone' ? 720 : 1440);
      if (f.kind === 'phone' && !f.em && f.density !== 'm') f.em = d.canvas.width / 18.5;
      paintFace(d.canvas, f);
    }
  }

  const g0 = getProgress();
  const follow = new Follower(g0.i + g0.p, 80);
  let running = false, active = true, last = performance.now(), lastScene = -1;
  const t0 = performance.now();
  const startsAtTop = scrollY < 40;

  function frame(now) {
    running = false;
    if (!active) return;
    const dt = Math.min(0.05, (now - last) / 1000); last = now;
    const target = getProgress();
    const g = target.i + target.p;
    const settled = reduce ? (follow.v = g, true) : follow.step(g, dt);
    let i = Math.min(target.max, Math.floor(follow.v + 1e-6));
    let p = Math.min(1, follow.v - i);
    if (reduce) p = p < 0.5 ? 0.62 : 0.9; // reduced motion: each scene at rest, no travel
    const t = startsAtTop && !reduce ? (now - t0) / 1000 : 99;
    const W = el.clientWidth, Hh = el.clientHeight;
    const layout = innerWidth <= 760 || innerWidth / innerHeight < 0.9 ? 'tall' : 'wide';
    const S = story({ i, p }, t, { glassOff: GLASS_OFF, layout, geo: 'wide', theme: th, intro: startsAtTop && !reduce && t < 3 });
    if (reduce && i !== lastScene) { el.classList.remove('fl-in'); void el.offsetWidth; el.classList.add('fl-in'); }
    lastScene = i;
    // the words step back where the scene asks them to, as on the 3D desk
    const chs = storyEl.querySelectorAll('.ch');
    chs.forEach((c, n) => { const cp = c.querySelector('.copy'); const want = n === i && S.copyAlpha < 0.999 ? S.copyAlpha.toFixed(3) : ''; if (cp.style.opacity !== want) cp.style.opacity = want; });
    el.parentElement.dataset.scene = storyEl.querySelectorAll('.ch')[i].dataset.scene;
    // live phone screen
    if (S.liveState) { const k = JSON.stringify(S.liveState); if (k !== live.dataset.k) { live.dataset.k = k; paintScreen(live, 'phone-live', S.liveState, th); dev.phone.key = ''; dev.pc.key = ''; } }
    // devices
    for (const k of ['pc', 'phone', 'tablet']) {
      const d = dev[k], st = S[k];
      paint(d, st.glass);
      const rot = ((st.rock || 0) + (st.shake || 0)) * (reduce ? 0 : 1);
      d.el.style.transform = `translate3d(${(st.x * K - d.w / 2).toFixed(1)}px, ${(-(st.lift || 0) * K - d.h).toFixed(1)}px, 0) rotate(${rot.toFixed(4)}rad)`;
    }
    const L = dev.laptop;
    L.el.style.transform = `translate3d(${(S.laptop.x * K - L.w / 2).toFixed(1)}px, ${(-(S.laptop.lift || 0) * K - L.h).toFixed(1)}px, 0)`;
    L.el.style.opacity = S.laptop.o;
    // walls
    plots.forEach((P, n) => {
      const w = S.walls.slice(n * 4, n * 4 + 4);
      P.back.style.transform = `scaleY(${w[0].toFixed(3)})`; P.left.style.transform = `scaleY(${w[1].toFixed(3)})`;
      P.right.style.transform = `scaleY(${w[2].toFixed(3)})`; P.front.style.transform = `scaleY(${w[3].toFixed(3)})`;
      P.back.style.opacity = w[0] > 0.01 ? 1 : 0;
    });
    // arches between the tops of the devices
    const top = (k) => ({ x: S[k].x * K, y: -(H[k] + 4) * K });
    const pairs = [['pc', 'phone', 22], ['phone', 'tablet', 14], ['pc', 'tablet', 40]];
    pairs.forEach(([a, b, lift], n) => {
      const A = top(a), B = top(b);
      const len = Math.hypot(B.x - A.x, B.y - A.y) + lift * K * 2;
      const c1x = lerp(A.x, B.x, 0.25), c2x = lerp(A.x, B.x, 0.75), cy = Math.min(A.y, B.y) - lift * K * 1.3;
      paths[n].setAttribute('d', `M${A.x} ${A.y}C${c1x} ${cy} ${c2x} ${cy} ${B.x} ${B.y}`);
      paths[n].style.strokeDasharray = `${len} ${len}`;
      paths[n].style.strokeDashoffset = `${len * (1 - (S.merge >= 1 ? S.arches[n] : 0))}`;
      paths[n].style.opacity = S.archAlpha;
    });
    ['pc', 'phone', 'tablet'].forEach((k, n) => { const T = top(k); nodes[n].setAttribute('cx', T.x); nodes[n].setAttribute('cy', T.y); nodes[n].style.transform = `scale(${S.merge >= 1 ? (S.nodes[k] || 0) : 0})`; nodes[n].style.transformOrigin = `${T.x}px ${T.y}px`; });
    // slips (none with reduced motion: the faces tell it)
    S.slips.forEach((st, n) => {
      const s = slips[n];
      if (!s) return;
      if (!st || st.o <= 0.01 || reduce) { s.style.opacity = 0; return; }
      s.style.opacity = st.o;
      s.style.transform = `translate3d(${(st.x * K).toFixed(1)}px, ${(-st.y * K).toFixed(1)}px, 0) translate(-50%, -50%) rotate(${(st.rz || 0).toFixed(3)}rad) scale(${(st.s || 1).toFixed(3)})`;
    });
    // the flat camera: fit the view's box into the free region of the stage, straight on
    const v = S.view;
    const t2 = reduce ? 1 : v.t;
    const bx = (b) => ({ x0: b[0], x1: b[3], y0: b[1], y1: b[4] });
    const A = bx(v.from.box), B = bx(v.to.box);
    const fb = { x0: lerp(A.x0, B.x0, t2), x1: lerp(A.x1, B.x1, t2), y0: lerp(A.y0, B.y0, t2), y1: lerp(A.y1, B.y1, t2) };
    const R = v.to.region.map((r, n) => lerp(v.from.region[n], r, t2));
    const rw = (R[2] - R[0]) * W, rh = (R[3] - R[1]) * Hh;
    const scale = Math.min(rw / ((fb.x1 - fb.x0) * K), rh / ((fb.y1 - fb.y0) * K)) * 0.94;
    const cx = (fb.x0 + fb.x1) / 2 * K, cy = -(fb.y0 + fb.y1) / 2 * K;
    const ox = (R[0] + R[2]) / 2 * W, oy = (R[1] + R[3]) / 2 * Hh;
    world.style.transform = `translate3d(${(ox - cx * scale).toFixed(1)}px, ${(oy - cy * scale).toFixed(1)}px, 0) scale(${scale.toFixed(4)})`;
    // tags
    for (const [id, tg] of Object.entries(S.tags)) {
      const e = tags[id];
      if (!tg || tg.o <= 0.01) { e.style.opacity = 0; continue; }
      e.style.opacity = tg.o;
      e.style.transform = `translate3d(${tg.x * K}px, ${3 * K}px, 0) translateX(-50%) scale(${(1 / scale).toFixed(3)})`;
    }
    for (const id of Object.keys(tags)) if (!S.tags[id]) tags[id].style.opacity = 0;
    if (!settled || (t < 3 && !reduce) || S.continuous) kick();
  }
  function kick() { if (!running && active) { running = true; requestAnimationFrame(frame); } }
  addEventListener('scroll', kick, { passive: true });
  addEventListener('resize', kick);
  fontsReady().then(kick);
  kick();
  return {
    setTheme(t) { th = t; for (const d of Object.values(dev)) d.key = ''; kick(); },
    pause() { active = false; },
    resume() { active = true; kick(); },
  };
}
