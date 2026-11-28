// Loaded only when the 3D is wanted: builds the engine, runs the frame loop on demand, keeps the frame
// rate honest (drops pixel ratio, then hands back to the flat version if the device cannot keep up).
import * as THREE from 'three';
import { createEngine } from './engine.js';
import { fontsReady } from '../lib/faces.js';
import { Follower } from '../lib/motion.js';

export async function boot({ canvas, tagsEl, story: storyEl, chapters, getProgress, getTheme, tier, onReady, onFail, query }) {
  let fadedCopy = null;
  const stageEl = canvas.parentElement;
  await fontsReady();
  // Each step yields to the browser, so building the desk never blocks scrolling or typing for long.
  const yieldFn = () => new Promise((r) => setTimeout(r, 0));
  const mark = (n) => performance.mark('axi:' + n);
  mark('start');
  let engine;
  try { engine = createEngine({ canvas, tagsEl, tier, theme: getTheme() }); } catch (e) { onFail('no-webgl'); return null; }
  mark('engine'); await yieldFn();
  engine.setTheme(getTheme()); mark('theme');
  await yieldFn();
  engine.resize();
  await yieldFn();
  await engine.compile(getProgress(), engine.layout(), yieldFn); mark('compiled');
  await yieldFn();
  await engine.warm(yieldFn); mark('warm');

  const g0 = getProgress();
  const follow = new Follower(g0.i + g0.p, 70);
  const startsAtTop = window.scrollY < 40 && !query.has('p');
  let t0 = performance.now();
  let running = false, visible = true, last = performance.now();
  const intervals = [];
  let failed = false;

  function frame(now) {
    running = false;
    if (!visible || failed) return;
    const dt = Math.min(0.05, (now - last) / 1000);
    intervals.push(now - last); if (intervals.length > 90) intervals.shift();
    last = now;
    const resized = engine.resize();
    const target = getProgress();
    const g = target.i + target.p;
    const settled = follow.step(g, dt);
    const i = Math.min(target.max, Math.floor(follow.v + 1e-6));
    const p = Math.min(1, follow.v - i);
    const t = startsAtTop ? (now - t0) / 1000 : 99;
    const intro = startsAtTop && t < 2.4;
    const cont = engine.render({ i, p }, t, engine.layout(), startsAtTop && t < 3);
    // a scene may ask the words to step back while the camera is in close
    const copy = chapters[i].querySelector('.copy');
    if (stageEl.dataset.scene !== chapters[i].dataset.scene) stageEl.dataset.scene = chapters[i].dataset.scene;
    const close = engine.state.copyAlpha < 0.5;
    if (close !== stageEl.classList.contains('is-close')) stageEl.classList.toggle('is-close', close);
    const a = engine.state.copyAlpha;
    if (fadedCopy && fadedCopy !== copy) { fadedCopy.style.opacity = ''; fadedCopy = null; }
    if (a < 0.999) { copy.style.opacity = a.toFixed(3); fadedCopy = copy; } else if (fadedCopy === copy) { copy.style.opacity = ''; fadedCopy = null; }
    if (!settled || intro || cont || resized) kick();
    else last = performance.now();
  }
  function kick() { if (!running) { running = true; requestAnimationFrame(frame); } }

  // Frame-rate guard: measure a short burst; lower the pixel ratio step by step; give up if it stays slow.
  async function guard() {
    const sample = () => new Promise((res) => {
      const ts = []; let n = 0;
      const step = (now) => { ts.push(now); if (++n < 26) { engine.render(getProgress(), 99, engine.layout(), false); requestAnimationFrame(step); } else res(ts); };
      requestAnimationFrame(step);
    });
    for (let k = 0; k < 4; k++) {
      const ts = await sample();
      const d = []; for (let j = 5; j < ts.length; j++) d.push(ts[j] - ts[j - 1]);
      d.sort((a, b) => a - b);
      const med = d[Math.floor(d.length / 2)];
      engine.lastMedianMs = med;
      if (med < 22 || query.has('force3d')) return true;
      if (engine.dpr > 1.01) { engine.setDpr(Math.max(1, engine.dpr - 0.35)); continue; }
      return med < 34;
    }
    return false;
  }

  const ok = await guard(); mark('guard');
  if (!ok) { failed = true; onFail('slow'); return null; }
  t0 = performance.now();
  onReady();
  new IntersectionObserver(([e]) => { visible = e.isIntersecting; if (visible) kick(); }).observe(storyEl);
  addEventListener('scroll', kick, { passive: true });
  addEventListener('resize', kick);
  if (matchMedia('(pointer: fine)').matches) {
    addEventListener('pointermove', (e) => {
      const r = canvas.getBoundingClientRect();
      const inside = e.clientY > r.top && e.clientY < r.bottom;
      engine.pointer((e.clientX - r.left) / r.width * 2 - 1, (e.clientY - r.top) / r.height * 2 - 1, inside);
      kick();
    }, { passive: true });
  }
  kick();
  return {
    engine,
    setTheme(t) { engine.setTheme(t); kick(); },
    kick,
    stats: () => ({ ...engine.stats(), medianFrameMs: engine.lastMedianMs, renderer: rendererName(engine.renderer) }),
  };
}

function rendererName(r) {
  const gl = r.getContext();
  const ext = gl.getExtension('WEBGL_debug_renderer_info');
  return ext ? gl.getParameter(ext.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER);
}
