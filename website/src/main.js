// AxiHub website: the page's own script. Small on purpose: the page is complete without it, the flat
// (non-3D) story runs from here, and the 3D is loaded only when the device and the visitor want it.
import { clamp } from './lib/motion.js';

const doc = document.documentElement;
const q = new URLSearchParams(location.search);
const story = document.getElementById('story');
const chapters = [...document.querySelectorAll('.ch')];
const stage = document.querySelector('.stage');
const canvas = document.querySelector('[data-gl]');
const flatEl = document.querySelector('[data-flat]');
const tagsEl = document.querySelector('[data-tags]');

// ------------------------------------------------------------------ theme: the system's, or the visitor's choice
const qTheme = q.get('theme');
if (qTheme === 'dark' || qTheme === 'light') doc.dataset.theme = qTheme;
const mqDark = matchMedia('(prefers-color-scheme: dark)');
const theme = () => doc.dataset.theme || (mqDark.matches ? 'dark' : 'light');
const listeners = new Set();
const onTheme = () => { const t = theme(); syncToggle(t); for (const f of listeners) f(t); };
const toggle = document.querySelector('[data-theme-toggle]');
function syncToggle(t) { toggle.setAttribute('aria-label', t === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'); }
toggle.addEventListener('click', () => {
  const next = theme() === 'dark' ? 'light' : 'dark';
  doc.dataset.theme = next;
  try { localStorage.setItem('axihub-theme', next); } catch (e) { /* private mode: the choice lasts for this page */ }
  onTheme();
});
mqDark.addEventListener('change', () => { if (!doc.dataset.theme || q.has('theme')) onTheme(); });
syncToggle(theme());

// ------------------------------------------------------------------ the bar gets a ground once the story is under it
const bar = document.getElementById('bar');
const solid = () => bar.classList.toggle('is-solid', scrollY > innerHeight * 0.6);
addEventListener('scroll', solid, { passive: true }); solid();

// ------------------------------------------------------------------ chapter text enters as its chapter arrives
const io = new IntersectionObserver((es) => { for (const e of es) if (e.isIntersecting) { e.target.closest('.ch').classList.add('is-in'); io.unobserve(e.target); } }, { rootMargin: '0px 0px -12% 0px' });
for (const ch of chapters) io.observe(ch.querySelector('.copy'));
chapters[0].classList.add('is-in');

// On phones the scene has its own band under the bar; its bottom edge is where the words are read.
function phoneBand() {
  const st = getComputedStyle(stage);
  if (st.marginBottom !== '0px') return 0;
  const r = stage.getBoundingClientRect();
  return r.top + r.height;
}
// ------------------------------------------------------------------ where the story is: which chapter, how far through
export function getProgress() {
  const vh = innerHeight;
  const band = phoneBand();
  let i = 0, p = 0;
  for (let k = 0; k < chapters.length; k++) {
    const r = chapters[k].getBoundingClientRect();
    let pk;
    if (band) {
      // a chapter takes the band as its heading comes into view, and keeps it until the next one does
      const B = band, S0 = vh - 48;
      pk = k === 0 ? (B - r.top) / (r.height - (S0 - B)) : (S0 - r.top) / r.height;
    } else pk = k === 0 ? -r.top / (r.height - vh) : (0.3 * vh - r.top) / (r.height - 0.7 * vh);
    if (k === 0 || pk >= 0) { i = k; p = clamp(pk); }
  }
  if (q.has('p')) { const v = parseFloat(q.get('p')); i = Math.min(chapters.length - 1, Math.floor(v)); p = clamp(v - i); }
  return { i, p, max: chapters.length - 1 };
}

// For review tools: scroll so that chapter i is at progress p (the inverse of getProgress).
window.__scrollToScene = (i, p) => {
  const vh = innerHeight, ch = chapters[i], band = phoneBand();
  const r = ch.getBoundingClientRect(), top = r.top + scrollY, h = r.height;
  let y;
  if (band) { const B = band, S0 = vh - 48; y = i === 0 ? top - B + p * (h - (S0 - B)) : top - S0 + p * h; }
  else if (i === 0) y = top + p * (h - vh);
  else y = top - 0.3 * vh + p * (h - 0.7 * vh);
  window.scrollTo(0, Math.max(0, Math.round(y)));
};

window.__axi = { getProgress };

// The download section's two objects: this PC and the phone, drawn as the app draws them, when they come near.
const dlSlots = document.querySelectorAll('.dl-dev');
if (dlSlots.length) {
  const dio = new IntersectionObserver(async (es) => {
    if (!es.some((e) => e.isIntersecting)) return;
    dio.disconnect();
    const [{ createDevice }, { paintFace, fontsReady }] = await Promise.all([import('./lib/devices2d.js'), import('./lib/faces.js'), import('./lib/devices2d.css')]);
    await fontsReady();
    const draw = () => dlSlots.forEach((slot) => {
      slot.innerHTML = '';
      const kind = slot.dataset.dev, h = slot.clientHeight;
      const d = createDevice(kind, kind === 'pc' ? h : h * 0.92, { tag: 'div', canvasPx: kind === 'pc' ? 900 : 360 });
      slot.append(d.el);
      d.paint(kind === 'pc' ? { kind: 'pc', mode: 'self', selfName: 'This PC', clip: { text: '14 Harbour Lane, flat 3', icon: 'copy' }, em: 24 }
        : { kind: 'phone', mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 64, notes: [{ initials: 'MO', title: 'Maya Okafor' }], count: 1 });
    });
    draw();
    listeners.add(draw);
  }, { rootMargin: '300px' });
  dlSlots.forEach((s) => dio.observe(s));
}

// ------------------------------------------------------------------ which version of the story to show
const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
const saveData = !!(navigator.connection && navigator.connection.saveData);
const lowMemory = (navigator.deviceMemory || 8) <= 2;
const coarse = matchMedia('(pointer: coarse)').matches;
const cores = navigator.hardwareConcurrency || 4;
// Creating a context here would cost a GPU start-up on the main thread; the 3D boot checks for real and
// falls back to the flat story if it cannot get one.
const webglOK = () => typeof WebGL2RenderingContext !== 'undefined';
const tier = q.get('tier') || (coarse ? (cores >= 8 ? 'mid' : 'low') : cores >= 8 ? 'high' : 'mid');
const mode = q.get('mode') || (reduce || saveData || lowMemory || !webglOK() ? 'flat' : '3d');
doc.dataset.mode = mode;

let flat = null, gl = null;
async function startFlat(reason) {
  if (flat) return;
  const { createFlat } = await import('./fallback/flat.js');
  flat = createFlat({ el: flatEl, getProgress, theme, reduce, story });
  listeners.add((t) => flat.setTheme(t));
  doc.dataset.flatReason = reason || '';
}

// after the first paint, so the words are on screen before any drawing starts
requestAnimationFrame(() => setTimeout(() => startFlat(mode === 'flat' ? 'chosen' : 'until-3d'), 0));

if (mode === '3d') {
  const go = async () => {
    const { boot } = await import('./three/boot.js');
    gl = await boot({
      canvas, tagsEl, story, chapters, getProgress, getTheme: theme, tier, query: q,
      onReady: () => { doc.classList.add('is-3d'); flat && flat.pause(); },
      onFail: (why) => { doc.classList.remove('is-3d'); doc.dataset.mode = 'flat'; doc.dataset.flatReason = why; canvas.remove(); flat && flat.resume(); },
    });
    if (gl) listeners.add((t) => gl.setTheme(t));
    Object.assign(window.__axi, { gl, flat });
  };
  // after the page has painted and settled, so the words and the flat story come first
  const idle = window.requestIdleCallback || ((f) => setTimeout(f, 200));
  let started = false;
  const start = () => { if (started) return; started = true; idle(go, { timeout: 1500 }); };
  const whenLoaded = (f) => (document.readyState === 'complete' ? f() : addEventListener('load', f, { once: true }));
  if (coarse) {
    // On phones the flat story carries the first seconds; the desk is built once the visitor starts
    // to move, or after a few quiet seconds, so it never competes with the first paint.
    whenLoaded(() => {
      setTimeout(start, 8000);
      for (const ev of ['scroll', 'touchstart', 'pointerdown']) addEventListener(ev, start, { once: true, passive: true });
    });
  } else {
    // On computers the desk is built as soon as the visitor moves the pointer, scrolls or types (or after
    // eight quiet seconds), so loading it never competes with reading the first screen.
    whenLoaded(() => {
      setTimeout(start, 8000);
      for (const ev of ['pointermove', 'scroll', 'keydown', 'pointerdown']) addEventListener(ev, start, { once: true, passive: true });
    });
  }
} else {
  window.__axi.flat = flat;
}
