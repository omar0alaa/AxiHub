// Study A: the website is the table. A real-time desk; scrolling acts on the devices standing on it.
import * as THREE from 'three';
import { createStage, aim, mixView } from '../shared/stage.js';
import { desktop, phone, tablet, materials, slip, contactShadow, displayScale } from '../shared/devices3d.js';
import { fontsReady, ICONS } from '../shared/faces.js';
import { range, smooth, easeInOut, easeOut, springScrub, springAt, arc, clamp, lerp, Follower, scrollProgress, theme, applyQueryTheme, reduced } from '../shared/motion.js';

applyQueryTheme();
const q = new URLSearchParams(location.search);
const canvas = document.getElementById('gl');
const section = document.getElementById('story');
const heroEl = document.querySelector('.hero');
const beatEl = document.querySelector('.beat');

const stage = createStage(canvas, { fov: 26, deskFront: 320, deskDepth: 400 });
const { scene, camera } = stage;
let M = materials(theme());

// ------------------------------------------------------------------ the objects
const pc = desktop(M), ph = phone(M), tb = tablet(M);
const items = [pc, ph, tb];
for (const it of items) {
  it.scale = displayScale(it.diag);
  it.group.scale.setScalar(it.scale);
  it.shadow = contactShadow(it.bbox.w * it.scale, (it.kind === 'pc' ? 22 : 7) * it.scale, 1, theme() === 'dark');
  scene.add(it.group, it.shadow);
}

// Two arrangements: a row on wide screens, a still life (the PC behind, phone and tablet in front) on tall ones.
const LAYOUTS = {
  wide: { pc: [-40, 0, -6], phone: [17, 0, 10], tablet: [52, 0, 2] },
  tall: { pc: [-4, 0, -30], phone: [-21, 0, 22], tablet: [17, 0, 26] },
};
const VIEWS = {
  wide: {
    hero: { tx: 8, ty: 20, tz: 0, az: -6, el: 10, dist: 335, sx: 0.23, sy: 0.1, fov: 26 },
    beat: { tx: -4, ty: 24, tz: 0, az: -17, el: 8, dist: 235, sx: 0.27, sy: 0.02, fov: 26 },
  },
  tall: {
    hero: { tx: -2, ty: 20, tz: 0, az: 0, el: 13, dist: 330, sx: 0, sy: 0.27, fov: 30 },
    beat: { tx: -8, ty: 22, tz: 0, az: -12, el: 11, dist: 250, sx: 0, sy: 0.2, fov: 30 },
  },
};
let mode = 'wide';
function place() {
  const { w, h } = stage.size();
  mode = w / h < 0.9 ? 'tall' : 'wide';
  const L = LAYOUTS[mode];
  for (const it of items) {
    const p = L[it.kind];
    it.base = new THREE.Vector3(...p);
    it.group.position.copy(it.base);
    it.shadow.position.set(p[0] + (it.kind === 'pc' ? 4 : 0), 0, p[2] + (it.kind === 'pc' ? -8 : 1));
  }
}

// ------------------------------------------------------------------ faces (synthetic, neutral content)
const NOTES = [
  { initials: 'MO', title: 'Maya Okafor', text: 'Running ten minutes late, save me a seat by the window' },
  { mono: '31', bg: '#E8A33C', fg: '#1d1300', title: 'Calendar', text: 'Design review at 14:00, room 2' },
];
const CLIP = '14 Harbour Lane, flat 3';
const faceState = { pcClip: null, phoneClip: null, wake: 1 };
function paintFaces() {
  const wk = faceState.wake;
  pc.glass.paint({ kind: 'pc', mode: 'self', selfName: 'This PC', clip: faceState.pcClip, wake: wk, em: 52 });
  ph.glass.paint({ kind: 'phone', mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 64, notes: NOTES, count: 2, clip: faceState.phoneClip, wake: wk });
  tb.glass.paint({ kind: 'tablet', mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 88, charging: true, notes: NOTES.slice(0, 1), count: 1, wake: wk });
}

// ------------------------------------------------------------------ the slip that carries the copy
const sl = slip(M, 26, 7.6, (ctx, W, H) => {
  const dark = theme() === 'dark';
  ctx.fillStyle = dark ? '#2D2D30' : '#FFFFFF';
  ctx.fillRect(0, 0, W, H);
  const em = H / 5.2;
  const p = new Path2D(ICONS.copy.s);
  ctx.save(); ctx.translate(em * 1.1, H / 2 - em * .75); ctx.scale(em * 1.5 / 24, em * 1.5 / 24);
  ctx.strokeStyle = dark ? '#B0AEA7' : '#57564F'; ctx.lineWidth = 2; ctx.lineCap = 'round'; ctx.lineJoin = 'round'; ctx.stroke(p); ctx.restore();
  ctx.fillStyle = dark ? '#B0AEA7' : '#57564F';
  ctx.font = `400 ${em * .82}px "Bricolage Grotesque", system-ui`;
  ctx.fillText('Copied on Study PC · 09:41', em * 3.2, H / 2 - em * .45);
  ctx.fillStyle = dark ? '#F1F0EC' : '#161615';
  ctx.font = `620 ${em * 1.12}px "Bricolage Grotesque", system-ui`;
  ctx.fillText(CLIP, em * 3.2, H / 2 + em * 1.05);
}, 1100);
scene.add(sl.group);

// ------------------------------------------------------------------ scroll choreography
const follow = new Follower(0, 70);
const tmp = new THREE.Vector3(), a = new THREE.Vector3(), b = new THREE.Vector3();
let introT0 = performance.now();
const INTRO = reduced() || q.has('p') ? 0 : 1;

function worldOf(it, local) {
  return it.group.localToWorld(local.clone());
}

function scene_at(p, tIntro) {
  const V = VIEWS[mode];
  // Camera: from the whole desk to the PC and the phone.
  const cam = easeInOut(range(p, 0.08, 0.34));
  const drift = range(p, 0.34, 1);
  const v = mixView(V.hero, V.beat, cam);
  v.az += drift * -3; v.dist -= drift * 8;
  const { w, h } = stage.size();
  aim(camera, v, w, h);

  // Intro on load: each device settles onto the desk with the app's bouncy spring, 90 ms apart.
  items.forEach((it, i) => {
    const t = Math.max(0, tIntro - i * 0.09);
    const y = INTRO ? (1 - springAt('bouncy', t)) * 9 : 0;
    it.group.position.y = it.base.y + y;
    const s = it.shadow.userData;
    s.contact.material.opacity = (theme() === 'dark' ? 0.75 : 0.42) * (1 - Math.min(1, y * 0.05));
  });

  // Hero text leaves, the beat text arrives.
  const out = range(p, 0.04, 0.17);
  heroEl.style.opacity = String(1 - easeOut(out));
  heroEl.style.transform = (mode === 'tall' ? '' : 'translateY(-50%) ') + `translate3d(0, ${-48 * easeInOut(out)}px, 0)`;
  heroEl.style.visibility = out >= 1 ? 'hidden' : 'visible';
  const bin = easeOut(range(p, 0.16, 0.3));
  beatEl.style.opacity = String(bin);
  beatEl.style.transform = (mode === 'tall' ? '' : 'translateY(-50%) ') + `translate3d(0, ${24 * (1 - bin)}px, 0)`;

  // The copy: the PC's face shows the new item, a slip rises out of the glass, flies, and sinks into the phone.
  const copied = p > 0.34;
  const landed = p > 0.7;
  const pcClip = copied ? { text: CLIP, icon: 'copy', fresh: !landed } : null;
  const phClip = landed ? { text: CLIP, icon: 'copy', fresh: p < 0.92 } : null;
  if (JSON.stringify(pcClip) !== JSON.stringify(faceState.pcClip) || JSON.stringify(phClip) !== JSON.stringify(faceState.phoneClip)) {
    faceState.pcClip = pcClip; faceState.phoneClip = phClip; paintFaces();
  }

  const rise = range(p, 0.38, 0.47), fly = range(p, 0.46, 0.64), sink = range(p, 0.63, 0.71);
  a.copy(worldOf(pc, pc.screenCenter)).add(tmp.set(0, -4, 2));
  const up = a.clone().add(tmp.set(4, 6, 16));
  b.copy(worldOf(ph, new THREE.Vector3(0, 11, 1.5)));
  const g = sl.group;
  if (p < 0.38 || p > 0.71) sl.setOpacity(0);
  else {
    if (fly <= 0) {
      const r = smooth(rise);
      g.position.lerpVectors(a, up, springScrub('smooth', rise, 0.7));
      g.scale.setScalar(lerp(0.55, 1, r));
      g.rotation.set(0, lerp(0, -0.12, r), lerp(0, 0.03, r));
      sl.setOpacity(Math.min(1, rise * 3));
    } else {
      const f = easeInOut(fly);
      arc(up, b.clone().add(tmp.set(0, 0, 6)), 14, f, g.position);
      g.rotation.set(Math.sin(f * Math.PI) * -0.08, lerp(-0.12, 0.18, f), lerp(0.03, -0.05, f) + Math.sin(f * Math.PI) * 0.06);
      const sk = smooth(sink);
      if (sink > 0) g.position.lerp(b, sk);
      g.scale.setScalar(lerp(1, 0.25, sk) * lerp(1, 0.78, f));
      sl.setOpacity(1 - sk);
    }
  }
  // Arrival: the phone gives a small hop (lifted, then the bouncy spring), its shadow tightening under it.
  const hop = range(p, 0.7, 0.86);
  const hy = hop > 0 && hop < 1 ? Math.sin(Math.min(1, hop * 2.2) * Math.PI) * 2.4 * (1 - springScrub('bouncy', hop, 0.7) * 0.2) : 0;
  ph.body.position.y = 0.55 + hy;
}

let dirty = true, running = false, visible = true, last = performance.now();
function frame(now) {
  running = false;
  if (!visible) return;
  const dt = Math.min(0.05, (now - last) / 1000); last = now;
  if (stage.resize()) { place(); dirty = true; }
  const target = q.has('p') ? parseFloat(q.get('p')) : scrollProgress(section);
  const settled = follow.step(target, dt);
  const tIntro = INTRO ? (now - introT0) / 1000 : 9;
  const introBusy = INTRO && tIntro < 1.6;
  if (introBusy || !settled || dirty) {
    if (INTRO && faceState.wake > 0) { faceState.wake = Math.max(0, 1 - tIntro / 0.6); paintFaces(); }
    scene_at(follow.v, tIntro);
    stage.render();
    dirty = false;
  }
  if (introBusy || !settled) kick();
}
function kick() { if (!running) { running = true; requestAnimationFrame(frame); } }

addEventListener('scroll', kick, { passive: true });
addEventListener('resize', () => { dirty = true; kick(); });
new IntersectionObserver(([e]) => { visible = e.isIntersecting; if (visible) { dirty = true; kick(); } }).observe(section);
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => retheme());

function retheme() {
  const t = theme();
  stage.setTheme(t);
  const N = materials(t);
  for (const k of Object.keys(M)) { M[k].color.copy(N[k].color); }
  sl.paint(); paintFaces(); dirty = true; kick();
}

fontsReady().then(() => {
  stage.setTheme(theme());
  retheme();
  stage.resize(); place();
  if (!INTRO) faceState.wake = 0;
  paintFaces(); sl.paint();
  introT0 = performance.now();
  document.documentElement.classList.add('gl-ready');
  kick();
});
window.__axi = { stage, follow };
