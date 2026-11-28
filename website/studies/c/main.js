// Study C: walls. Seen from above like an architect's model: each device stands in its own walled plot, the
// way each maker keeps its continuity features inside its own products. Scrolling takes the walls down.
import * as THREE from 'three';
import { createStage, mixView } from '../shared/stage.js';
import { desktop, phone, tablet, materials, contactShadow, displayScale } from '../shared/devices3d.js';
import { fontsReady } from '../shared/faces.js';
import { range, smooth, easeInOut, easeOut, springScrub, springAt, lerp, clamp, Follower, scrollProgress, theme, applyQueryTheme, reduced } from '../shared/motion.js';

applyQueryTheme();
const q = new URLSearchParams(location.search);
const canvas = document.getElementById('gl');
const section = document.getElementById('story');
const heroEl = document.querySelector('.hero');
const beatEl = document.querySelector('.beat');
const labelEls = [...document.querySelectorAll('.labels span')];

const stage = createStage(canvas, { deskFront: 400, deskDepth: 900 });
const { scene } = stage;
const camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 1, 4000);
Object.assign(stage.key.shadow.camera, { left: -230, right: 230, top: 200, bottom: -200 });
stage.key.shadow.camera.updateProjectionMatrix();
let M = materials(theme());

const pc = desktop(M), ph = phone(M), tb = tablet(M);
const items = [pc, ph, tb];
for (const it of items) {
  it.scale = displayScale(it.diag);
  it.group.scale.setScalar(it.scale);
  it.shadow = contactShadow(it.bbox.w * it.scale, (it.kind === 'pc' ? 22 : 7) * it.scale, 1, theme() === 'dark');
  scene.add(it.group, it.shadow);
}

// ------------------------------------------------------------------ the plots and their walls
const PLOT = 96, WALL_H = 34, WALL_T = 3;
const TINTS = {
  light: [0xdcdfe4, 0xe7dfd4, 0xdbe2da],
  dark: [0x1b1d22, 0x221f1b, 0x1b211d],
};
const wallMat = new THREE.MeshStandardMaterial({ color: 0xffffff, roughness: 0.94 });
const capMat = new THREE.MeshStandardMaterial({ color: 0xffffff, roughness: 0.9 });
const plots = [0, 1, 2].map((i) => {
  const g = new THREE.Group();
  const floorMat = new THREE.MeshStandardMaterial({ color: TINTS.light[i], roughness: 0.95, transparent: true });
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(PLOT, PLOT), floorMat);
  floor.rotation.x = -Math.PI / 2; floor.position.y = 0.05; floor.receiveShadow = true;
  g.add(floor);
  const walls = [];
  const mk = (w, d, x, z) => {
    const wg = new THREE.Group();
    const m = new THREE.Mesh(new THREE.BoxGeometry(w, WALL_H, d), [wallMat, wallMat, capMat, wallMat, wallMat, wallMat]);
    m.position.y = WALL_H / 2; m.castShadow = true; m.receiveShadow = true;
    wg.add(m); wg.position.set(x, 0, z);
    g.add(wg); walls.push(wg);
  };
  const h = PLOT / 2;
  mk(PLOT + WALL_T, WALL_T, 0, -h);   // back
  mk(WALL_T, PLOT + WALL_T, -h, 0);   // left
  mk(WALL_T, PLOT + WALL_T, h, 0);    // right
  mk(PLOT + WALL_T, WALL_T, 0, h);    // front
  scene.add(g);
  return { g, floor, floorMat, walls };
});

// ------------------------------------------------------------------ the links that appear once they are paired
const linkMat = new THREE.MeshBasicMaterial({ color: 0x2f5bff, transparent: true });
const links = [[pc, ph], [ph, tb], [tb, pc]].map(([a, b]) => {
  const mesh = new THREE.Mesh(new THREE.BufferGeometry(), linkMat);
  scene.add(mesh);
  return { a, b, mesh };
});
const TOP = { pc: 47, phone: 35, tablet: 31 };
const nodes = items.map(() => { const n = new THREE.Mesh(new THREE.SphereGeometry(1.5, 24, 16), linkMat); scene.add(n); return n; });
function buildLinks() {
  items.forEach((it, i) => nodes[i].position.copy(it.group.position).add(new THREE.Vector3(0, TOP[it.kind] + 3, it.kind === 'pc' ? -2 : 3)));
  for (const L of links) {
    const A = nodes[items.indexOf(L.a)].position.clone();
    const B = nodes[items.indexOf(L.b)].position.clone();
    const mid = A.clone().lerp(B, 0.5); mid.y += 10 + A.distanceTo(B) * 0.32; mid.z -= 6;
    const curve = new THREE.QuadraticBezierCurve3(A, mid, B);
    L.mesh.geometry.dispose();
    L.mesh.geometry = new THREE.TubeGeometry(curve, 80, 0.42, 8, false);
    L.count = L.mesh.geometry.index.count;
  }
}

// ------------------------------------------------------------------ layouts and views
const LAYOUTS = {
  wide: { plots: [[-108, 0], [0, 0], [108, 0]], merged: { pc: [-40, -6], phone: [17, 10], tablet: [52, 2] } },
  tall: { plots: [[-16, -100], [0, 0], [16, 100]], merged: { pc: [-4, -30], phone: [-21, 22], tablet: [17, 26] } },
};
const VIEWS = {
  wide: {
    hero: { tx: 30, ty: 8, tz: 6, az: -32, el: 40, size: 286, sx: 0.24, sy: 0.08 },
    beat: { tx: 8, ty: 26, tz: 0, az: -16, el: 17, size: 150, sx: 0.2, sy: 0.06 },
  },
  tall: {
    hero: { tx: 8, ty: 6, tz: 0, az: -30, el: 46, size: 600, sx: 0, sy: 0.25 },
    beat: { tx: -2, ty: 26, tz: 4, az: -14, el: 20, size: 190, sx: 0, sy: 0.22 },
  },
};
let mode = 'wide';
function aimOrtho(v, W, H) {
  const az = THREE.MathUtils.degToRad(v.az), el = THREE.MathUtils.degToRad(v.el), d = 900;
  camera.position.set(v.tx + d * Math.cos(el) * Math.sin(az), v.ty + d * Math.sin(el), v.tz + d * Math.cos(el) * Math.cos(az));
  camera.lookAt(v.tx, v.ty, v.tz);
  const hh = v.size / 2, hw = hh * W / H;
  camera.left = -hw - v.sx * 2 * hw; camera.right = hw - v.sx * 2 * hw;
  camera.top = hh + v.sy * 2 * hh; camera.bottom = -hh + v.sy * 2 * hh;
  camera.near = 1; camera.far = 3000;
  camera.updateProjectionMatrix();
}

function place() {
  const { w, h } = stage.size();
  mode = w / h < 0.9 ? 'tall' : 'wide';
  const L = LAYOUTS[mode];
  plots.forEach((P, i) => P.g.position.set(L.plots[i][0], 0, L.plots[i][1]));
}

// ------------------------------------------------------------------ faces
const NOTES = [{ initials: 'MO', title: 'Maya Okafor', text: 'Running ten minutes late' }];
const fs = { code: 0, matched: false };
function paintFaces() {
  if (fs.code > 0) {
    const c = { mode: 'code', code: '416902', rise: fs.code, matched: fs.matched };
    pc.glass.paint({ kind: 'pc', ...c, codeLabel: 'Does Pixel phone show this code?', em: 40 });
    ph.glass.paint({ kind: 'phone', ...c, codeLabel: 'Pairing with Study PC', em: 44 });
    tb.glass.paint({ kind: 'tablet', ...c, codeLabel: 'Pairing with Study PC', em: 50 });
    return;
  }
  pc.glass.paint({ kind: 'pc', mode: 'self', em: 56 });
  ph.glass.paint({ kind: 'phone', mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 64, notes: NOTES, count: 1 });
  tb.glass.paint({ kind: 'tablet', mode: 'idle', density: 'm', network: 'Home Wi-Fi', battery: 88, charging: true });
}

// ------------------------------------------------------------------ choreography
const follow = new Follower(0, 70);
const INTRO = reduced() || q.has('p') ? 0 : 1;
let introT0 = performance.now();
const v3 = new THREE.Vector3();

function sceneAt(p, tIntro) {
  const { w, h } = stage.size();
  const V = VIEWS[mode], L = LAYOUTS[mode];
  const cam = easeInOut(range(p, 0.12, 0.44));
  aimOrtho(mixView(V.hero, V.beat, cam), w, h);

  // walls sink into the floor, plot by plot, wall by wall; on load they rise out of it
  plots.forEach((P, i) => {
    P.walls.forEach((wg, j) => {
      const k = i * 4 + j;
      const up = INTRO ? springAt('smooth', Math.max(0, tIntro - 0.1 - k * 0.035)) : 1;
      const down = easeInOut(range(p, 0.08 + k * 0.012, 0.22 + k * 0.012));
      const s = Math.max(0.0001, up * (1 - down));
      wg.scale.y = s; wg.visible = s > 0.002;
    });
    const merge = smooth(range(p, 0.22, 0.4));
    P.floorMat.opacity = 1 - merge;
    P.floor.visible = merge < 0.999;
  });

  // the devices slide out of their plots onto one desk
  const slide = easeInOut(range(p, 0.2, 0.42));
  items.forEach((it, i) => {
    const pl = L.plots[i], m = L.merged[it.kind];
    const back = it.kind === 'pc' ? -8 : 4;
    const x = lerp(pl[0], m[0], slide), z = lerp(pl[1] + back, m[1], slide);
    const drop = INTRO ? (1 - springAt('bouncy', Math.max(0, tIntro - 0.35 - i * 0.08))) * 10 : 0;
    it.group.position.set(x, drop, z);
    it.shadow.position.set(x + (it.kind === 'pc' ? 4 : 0), 0, z + (it.kind === 'pc' ? -8 : 1));
  });

  // labels under each plot, projected from the scene
  const lo = 1 - range(p, 0.04, 0.14);
  labelEls.forEach((el, i) => {
    const P = plots[i].g.position;
    // under the front wall on wide screens; beside the plot on tall ones, where the next plot sits below
    const side = mode === 'tall' ? (i === 0 ? 1 : -1) : 0;
    if (side) v3.set(P.x + side * (PLOT / 2 + 8), 0, P.z); else v3.set(P.x, 0, P.z + PLOT / 2 + 4);
    v3.project(camera);
    let x = (v3.x * 0.5 + 0.5) * w, y = (-v3.y * 0.5 + 0.5) * h;
    el.style.textAlign = side > 0 ? 'left' : side < 0 ? 'right' : 'center';
    if (side) { x += side > 0 ? el.offsetWidth / 2 : -el.offsetWidth / 2; y -= 20; }
    x = clamp(x, el.offsetWidth / 2 + 12, w - el.offsetWidth / 2 - 12);
    const intro = INTRO ? clamp((tIntro - 0.7 - i * 0.08) / 0.4) : 1;
    el.style.transform = `translate3d(${x.toFixed(1)}px, ${(y + 14 + (1 - intro) * 10).toFixed(1)}px, 0) translateX(-50%)`;
    el.style.opacity = (lo * intro).toFixed(3);
  });

  // text
  const out = range(p, 0.05, 0.2);
  heroEl.style.opacity = 1 - easeOut(out);
  heroEl.style.transform = `translate3d(0, ${-40 * easeInOut(out)}px, 0)`;
  heroEl.style.visibility = out >= 1 ? 'hidden' : 'visible';
  const bin = easeOut(range(p, 0.38, 0.5));
  beatEl.style.opacity = bin;
  beatEl.style.transform = `translate3d(0, ${24 * (1 - bin)}px, 0)`;

  // pairing: both screens show the same six digits, then the links draw between all three
  const code = range(p, 0.44, 0.54);
  const matched = p > 0.6;
  const showCode = p > 0.44 && p < 0.7;
  const nc = showCode ? Math.max(0.001, code) : 0;
  if (nc !== fs.code || matched !== fs.matched) { fs.code = nc; fs.matched = matched; paintFaces(); }
  if (Math.abs(slide - (sceneAt.lastSlide ?? -1)) > 1e-4) { buildLinks(); sceneAt.lastSlide = slide; }
  links.forEach((Lk, i) => {
    const d = easeInOut(range(p, 0.58 + i * 0.05, 0.72 + i * 0.05));
    Lk.mesh.visible = d > 0.001;
    Lk.mesh.geometry.setDrawRange(0, Math.floor((Lk.count / 3) * d) * 3);
  });
  linkMat.opacity = 1 - 0.45 * range(p, 0.8, 0.95);
  nodes.forEach((n, i) => { const k = springScrub('bouncy', range(p, 0.55 + i * 0.03, 0.66 + i * 0.03), 0.8); n.scale.setScalar(Math.max(0.0001, k)); n.visible = k > 0.001; });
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
  const busy = INTRO && tIntro < 1.8;
  if (busy || !settled || dirty) {
    sceneAt(follow.v, tIntro);
    stage.renderer.render(scene, camera);
    dirty = false;
  }
  if (busy || !settled) kick();
}
function kick() { if (!running) { running = true; requestAnimationFrame(frame); } }
addEventListener('scroll', kick, { passive: true });
addEventListener('resize', () => { dirty = true; kick(); });
new IntersectionObserver(([e]) => { visible = e.isIntersecting; if (visible) { dirty = true; kick(); } }).observe(section);

function retheme() {
  const t = theme();
  stage.setTheme(t);
  const N = materials(t);
  for (const k of Object.keys(M)) M[k].color.copy(N[k].color);
  const dark = t === 'dark';
  wallMat.color.set(dark ? 0x2d2d30 : 0xf7f6f2);
  capMat.color.set(dark ? 0x3a3a3e : 0xffffff);
  plots.forEach((P, i) => P.floorMat.color.set(TINTS[t][i]));
  linkMat.color.set(dark ? 0x7d97ff : 0x2f5bff);
  paintFaces(); dirty = true; kick();
}
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', retheme);

fontsReady().then(() => {
  retheme();
  stage.resize(); place();
  paintFaces();
  introT0 = performance.now();
  kick();
});
window.__axi = { stage };
