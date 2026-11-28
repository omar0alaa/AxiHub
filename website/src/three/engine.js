// The 3D desk: renderer, studio, desk, devices, walls, arches, slips, painting and camera framing.
// story.js decides, for a scroll position, what every object does; this file makes it so and draws it.
import * as THREE from 'three';
import { RectAreaLightUniformsLib } from 'three/addons/lights/RectAreaLightUniformsLib.js';
import { makeEnvironment } from './env.js';
import { contactShadows } from './contact.js';
import { makeDesk } from './desk.js';
import { makeMaterials, themeMaterials, desktop, phone, tablet, laptopGhost, slip, slab, displayScale } from './devices.js';
import { paintFace, ICONS } from '../lib/faces.js';
import { paintScreen } from '../lib/screens.js';
import { story, LAYOUT } from './story.js';
import { clamp, lerp } from '../lib/motion.js';

const FONT = '"Bricolage Grotesque", "Segoe UI", system-ui, sans-serif';
const v3 = new THREE.Vector3(), v3b = new THREE.Vector3(), box = new THREE.Box3();

export function createEngine({ canvas, tagsEl, tier, theme: initialTheme }) {
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: 'high-performance', stencil: false });
  const maxDpr = tier === 'high' ? 2 : tier === 'mid' ? 1.6 : 1.3;
  let dpr = Math.min(window.devicePixelRatio || 1, maxDpr);
  renderer.setPixelRatio(dpr);
  renderer.setClearColor(0x000000, 0);
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.NeutralToneMapping;
  renderer.shadowMap.enabled = tier !== 'low';
  // no synchronous shader-status checks: they stall the page while the GPU process compiles
  renderer.debug.checkShaderErrors = false;
  renderer.shadowMap.type = THREE.PCFShadowMap;
  RectAreaLightUniformsLib.init();

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(24, 1, 10, 5000);
  const M = makeMaterials();

  // ---------------------------------------------------------------- light
  const hemi = new THREE.HemisphereLight(0xffffff, 0xcfc9bd, 0.5);
  const key = new THREE.DirectionalLight(0xfff6ea, 1);
  key.position.set(-120, 190, 150);
  key.castShadow = renderer.shadowMap.enabled;
  key.shadow.mapSize.set(tier === 'high' ? 2048 : 1024, tier === 'high' ? 2048 : 1024);
  Object.assign(key.shadow.camera, { left: -210, right: 210, top: 140, bottom: -140, near: 20, far: 700 });
  key.shadow.bias = -0.0003; key.shadow.normalBias = 0.05; key.shadow.radius = 5; key.shadow.blurSamples = 12;
  const rim = new THREE.DirectionalLight(0xbfd0ff, 0);
  // night rim lights: low and from both sides, so they trace the devices' edges and barely touch the desk
  rim.position.set(-260, 34, -90);
  const rim2 = new THREE.DirectionalLight(0xe4e8f2, 0);
  rim2.position.set(260, 34, -90);
  scene.add(hemi, key, key.target, rim, rim2);

  // ---------------------------------------------------------------- desk, contact shadows
  const desk = makeDesk({ width: 640, depth: 330 });
  desk.group.position.z = 80;
  scene.add(desk.group);
  const contact = contactShadows(renderer, { width: 380, depth: 150, height: 70, res: tier === 'low' ? 256 : 512, blur: 2.2, opacity: 0.7 });
  contact.group.position.set(0, 0, -6);
  scene.add(contact.group);
  let contactDirty = true;

  // ---------------------------------------------------------------- devices
  const scale = tier === 'low' ? 0.5 : tier === 'mid' ? 0.66 : 1; // texture size: smaller screens need fewer pixels and paint faster
  const pc = desktop(M, { px: Math.round(2048 * scale) });
  const ph = phone(M, { px: Math.round(720 * scale) });
  const tb = tablet(M, { px: Math.round(1440 * scale) });
  const lp = laptopGhost();
  const devices = { pc, phone: ph, tablet: tb, laptop: lp };
  for (const d of Object.values(devices)) {
    d.scale = displayScale(d.diag);
    d.group.scale.setScalar(d.scale);
    scene.add(d.group);
  }
  // where each device's glass sits relative to its base (world cm), for things that fly into it
  const glassOff = {};
  for (const k of ['pc', 'phone', 'tablet']) {
    const d = devices[k];
    d.group.position.set(0, 0, 0); d.group.updateMatrixWorld(true);
    const w = d.glass.face.getWorldPosition(new THREE.Vector3());
    glassOff[k] = { x: w.x, y: w.y, z: w.z };
  }

  // ---------------------------------------------------------------- the walls each maker keeps
  const wallMat = new THREE.MeshPhysicalMaterial({ color: 0xf4f3ef, roughness: 0.9, sheen: 0.3, sheenRoughness: 0.8 });
  const plots = LAYOUT.plots.map((pl, i) => {
    const g = new THREE.Group();
    g.position.set(pl[0], 0, pl[1]);
    const floorMat = new THREE.MeshStandardMaterial({ color: 0xffffff, roughness: 0.95, transparent: true, depthWrite: false });
    const PW = LAYOUT.plotW[i], PD = LAYOUT.plotD[i];
    const floor = new THREE.Mesh(new THREE.PlaneGeometry(PW, PD), floorMat);
    floor.rotation.x = -Math.PI / 2; floor.position.y = 0.04; floor.receiveShadow = true;
    g.add(floor);
    const walls = [];
    const T = 2.4;
    const mk = (w, d, x, z, ht) => {
      const wg = new THREE.Group();
      const m = new THREE.Mesh(slab(w, ht, d, 0.5, 0.4), wallMat);
      m.position.y = ht / 2; m.castShadow = true; m.receiveShadow = true;
      wg.add(m); wg.position.set(x, 0, z); wg.userData.h = ht;
      g.add(wg); walls.push(wg);
    };
    mk(PW + T, T, 0, -PD / 2, LAYOUT.wallH);
    mk(T, PD + T, -PW / 2, 0, LAYOUT.wallH);
    mk(T, PD + T, PW / 2, 0, LAYOUT.wallH);
    mk(PW + T, T, 0, PD / 2, LAYOUT.frontH);
    scene.add(g);
    return { g, floor, floorMat, walls };
  });

  // ---------------------------------------------------------------- arches: the links between paired devices
  const linkMat = new THREE.MeshBasicMaterial({ color: 0x2f5bff, transparent: true, toneMapped: false });
  const nodeMat = new THREE.MeshBasicMaterial({ color: 0x2f5bff, transparent: true, toneMapped: false });
  const pulseMat = new THREE.MeshBasicMaterial({ color: 0x2f5bff, transparent: true, toneMapped: false });
  const nodes = {}, arches = [];
  for (const k of ['pc', 'phone', 'tablet']) { nodes[k] = new THREE.Mesh(new THREE.SphereGeometry(1.25, 24, 16), nodeMat); scene.add(nodes[k]); }
  function buildArches() {
    for (const a of arches) { scene.remove(a.mesh); a.mesh.geometry.dispose(); for (const p of a.pulses) scene.remove(p); }
    arches.length = 0;
    const top = (d) => {
      d.group.updateMatrixWorld(true);
      box.setFromObject(d.body);
      return new THREE.Vector3((box.min.x + box.max.x) / 2, box.max.y + 4, (box.min.z + box.max.z) / 2 + 2);
    };
    const P = { pc: top(pc), phone: top(ph), tablet: top(tb) };
    for (const k of Object.keys(P)) nodes[k].position.copy(P[k]);
    // three links, each with its own height and depth so they read as separate bridges
    const spec = [['pc', 'phone', 22, 6], ['phone', 'tablet', 14, 4], ['pc', 'tablet', 40, -14]];
    for (const [a, b, lift, dz] of spec) {
      const A = P[a], B = P[b];
      const c1 = A.clone().lerp(B, 0.25); c1.y += lift; c1.z += dz;
      const c2 = A.clone().lerp(B, 0.75); c2.y += lift; c2.z += dz;
      const curve = new THREE.CubicBezierCurve3(A, c1, c2, B);
      const mesh = new THREE.Mesh(new THREE.TubeGeometry(curve, 96, 0.36, 8, false), linkMat);
      mesh.renderOrder = 3;
      scene.add(mesh);
      const pulses = [0, 1, 2].map(() => { const s = new THREE.Mesh(new THREE.SphereGeometry(1.1, 16, 12), pulseMat); s.visible = false; scene.add(s); return s; });
      arches.push({ mesh, curve, count: mesh.geometry.index.count, pulses });
    }
  }

  // ---------------------------------------------------------------- slips
  const paperColors = () => (theme === 'dark' ? { paper: '#2D2D30', ink: '#F1F0EC', ink2: '#B0AEA7', soft: '#37373A', accent: '#7D97FF' } : { paper: '#FFFFFF', ink: '#161615', ink2: '#57564F', soft: '#EDEBE7', accent: '#2F5BFF' });
  const strokeIcon = (ctx, name, x, y, s, color, lw = 2) => {
    const p = new Path2D(ICONS[name].s);
    ctx.save(); ctx.translate(x, y); ctx.scale(s / 24, s / 24); ctx.strokeStyle = color; ctx.lineWidth = lw; ctx.lineCap = 'round'; ctx.lineJoin = 'round'; ctx.stroke(p); ctx.restore();
  };
  const clipSlip = slip(26, 7.4, (ctx, W, H) => {
    const C = paperColors(), u = H / 7.4;
    ctx.fillStyle = C.paper; ctx.fillRect(0, 0, W, H);
    ctx.fillStyle = C.soft; ctx.beginPath(); ctx.roundRect(u * 1.1, u * 1.4, u * 4.6, u * 4.6, u * 1.2); ctx.fill();
    strokeIcon(ctx, 'copy', u * 2.1, u * 2.4, u * 2.6, C.ink2, 2);
    ctx.fillStyle = C.ink2; ctx.font = `500 ${u * 1.25}px ${FONT}`;
    ctx.fillText('Copied on Study PC · 09:41', u * 7, u * 3.1);
    ctx.fillStyle = C.ink; ctx.font = `650 ${u * 1.75}px ${FONT}`;
    ctx.fillText('14 Harbour Lane, flat 3', u * 7, u * 5.5);
  });
  const noteDraw = (ctx, W, H) => {
    const C = paperColors(), u = H / 8.2;
    ctx.fillStyle = C.paper; ctx.fillRect(0, 0, W, H);
    ctx.fillStyle = C.soft; ctx.beginPath(); ctx.arc(u * 3.3, u * 4.1, u * 2.2, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = C.ink2; ctx.font = `650 ${u * 1.5}px ${FONT}`; ctx.textAlign = 'center'; ctx.fillText('MO', u * 3.3, u * 4.65); ctx.textAlign = 'left';
    ctx.fillStyle = C.ink2; ctx.font = `500 ${u * 1.15}px ${FONT}`; ctx.fillText('Message · Phone · 09:42', u * 6.4, u * 2.4);
    ctx.fillStyle = C.ink; ctx.font = `680 ${u * 1.55}px ${FONT}`; ctx.fillText('Maya Okafor', u * 6.4, u * 4.3);
    ctx.fillStyle = C.ink; ctx.font = `450 ${u * 1.3}px ${FONT}`; ctx.fillText('Running ten minutes late, save me', u * 6.4, u * 6.0);
    ctx.fillText('a seat by the window', u * 6.4, u * 7.5);
  };
  const noteSlips = [slip(27, 8.2, noteDraw), slip(27, 8.2, noteDraw)];
  const drawPhoto = (ctx, W, H) => {
    const C = paperColors(), u = W / 13;
    ctx.fillStyle = C.paper; ctx.fillRect(0, 0, W, H);
    // a flat drawn photograph: harbour at dusk
    const x0 = u * 0.8, y0 = u * 0.8, w = W - u * 1.6, h = u * 9.4;
    ctx.save(); ctx.beginPath(); ctx.roundRect(x0, y0, w, h, u * 0.7); ctx.clip();
    ctx.fillStyle = '#2E3B5C'; ctx.fillRect(x0, y0, w, h);
    ctx.fillStyle = '#E9A86B'; ctx.beginPath(); ctx.arc(x0 + w * 0.68, y0 + h * 0.52, w * 0.16, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = '#1E2A44'; ctx.fillRect(x0, y0 + h * 0.58, w, h);
    ctx.fillStyle = '#C98E5E'; ctx.fillRect(x0 + w * 0.5, y0 + h * 0.62, w * 0.36, h * 0.02); ctx.fillRect(x0 + w * 0.56, y0 + h * 0.68, w * 0.24, h * 0.02);
    ctx.fillStyle = '#121A2E'; ctx.beginPath(); ctx.moveTo(x0 + w * 0.12, y0 + h * 0.74); ctx.lineTo(x0 + w * 0.42, y0 + h * 0.74); ctx.lineTo(x0 + w * 0.36, y0 + h * 0.82); ctx.lineTo(x0 + w * 0.18, y0 + h * 0.82); ctx.closePath(); ctx.fill();
    ctx.fillRect(x0 + w * 0.26, y0 + h * 0.46, w * 0.012, h * 0.28);
    ctx.restore();
    ctx.fillStyle = C.ink; ctx.font = `650 ${u * 1.1}px ${FONT}`; ctx.fillText('Harbour at dusk.jpg', u * 0.9, u * 12);
    ctx.fillStyle = C.ink2; ctx.font = `450 ${u * 0.95}px ${FONT}`; ctx.fillText('4.2 MB · Photo', u * 0.9, u * 13.6);
  };
  const fileCard = slip(13, 15, drawPhoto, { pxW: 640, r: 1.2 }); fileCard.draw = drawPhoto;
  const fileCard2 = slip(13, 15, fileCard.draw, { pxW: 640, r: 1.2 }), fileCard3 = slip(13, 15, fileCard.draw, { pxW: 640, r: 1.2 });
  const bubbleSlip = slip(26, 7.6, (ctx, W, H) => {
    const C = paperColors(), u = H / 7.6;
    ctx.fillStyle = C.paper; ctx.fillRect(0, 0, W, H);
    ctx.fillStyle = C.soft; ctx.beginPath(); ctx.arc(u * 3.4, u * 3.8, u * 2.2, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = C.ink2; ctx.font = `650 ${u * 1.5}px ${FONT}`; ctx.textAlign = 'center'; ctx.fillText('MO', u * 3.4, u * 4.35); ctx.textAlign = 'left';
    ctx.fillStyle = C.ink2; ctx.font = `500 ${u * 1.15}px ${FONT}`; ctx.fillText('Text message · Maya Okafor', u * 6.6, u * 2.7);
    ctx.fillStyle = C.ink; ctx.font = `620 ${u * 1.6}px ${FONT}`; ctx.fillText('Got it, thank you!', u * 6.6, u * 4.7);
    ctx.fillText('See you at seven.', u * 6.6, u * 6.6);
  });
  const callCard = slip(28, 11, (ctx, W, H) => {
    const C = paperColors(), u = H / 11;
    ctx.fillStyle = C.paper; ctx.fillRect(0, 0, W, H);
    ctx.fillStyle = C.ink2; ctx.font = `500 ${u * 1.15}px ${FONT}`; ctx.fillText('Incoming call · Phone · Personal SIM', u * 1.6, u * 2.4);
    ctx.fillStyle = C.ink; ctx.font = `700 ${u * 2}px ${FONT}`; ctx.fillText('Maya Okafor', u * 1.6, u * 4.8);
    ctx.fillStyle = C.ink2; ctx.font = `450 ${u * 1.3}px ${FONT}`; ctx.fillText('+1 555 0142', u * 1.6, u * 6.6);
    const pill = (x, w, bg, fg, label) => { ctx.fillStyle = bg; ctx.beginPath(); ctx.roundRect(x, u * 7.9, w, u * 2.2, u * 1.1); ctx.fill(); ctx.fillStyle = fg; ctx.font = `650 ${u * 1.2}px ${FONT}`; ctx.textAlign = 'center'; ctx.fillText(label, x + w / 2, u * 9.4); ctx.textAlign = 'left'; };
    pill(u * 1.6, u * 7.4, theme === 'dark' ? '#FF7A66' : '#C8321F', theme === 'dark' ? '#0D0E12' : '#fff', 'Decline');
    pill(u * 9.6, u * 7.4, C.soft, C.ink, 'Silence');
    pill(u * 17.6, u * 8.8, C.accent, theme === 'dark' ? '#0D0E12' : '#fff', 'Answer');
  });
  const albumCard = slip(24, 9, (ctx, W, H) => {
    const C = paperColors(), u = H / 9, s = u * 6.6, x = u * 1.2, y = u * 1.2;
    ctx.fillStyle = C.paper; ctx.fillRect(0, 0, W, H);
    ctx.save(); ctx.beginPath(); ctx.roundRect(x, y, s, s, s * 0.16); ctx.clip();
    ctx.fillStyle = '#E9B48A'; ctx.fillRect(x, y, s, s);
    ctx.fillStyle = '#F5D6A8'; ctx.beginPath(); ctx.arc(x + s * 0.62, y + s * 0.52, s * 0.2, 0, Math.PI * 2); ctx.fill();
    ctx.fillStyle = '#3E5C7A'; ctx.fillRect(x, y + s * 0.6, s, s * 0.4);
    ctx.fillStyle = '#2B4560'; ctx.fillRect(x, y + s * 0.88, s, s * 0.12);
    ctx.restore();
    ctx.fillStyle = C.ink2; ctx.font = `500 ${u * 1.1}px ${FONT}`; ctx.fillText('Playing on Phone', u * 9.2, u * 3);
    ctx.fillStyle = C.ink; ctx.font = `700 ${u * 1.9}px ${FONT}`; ctx.fillText('Low Tide', u * 9.2, u * 5.2);
    ctx.fillStyle = C.ink2; ctx.font = `450 ${u * 1.2}px ${FONT}`; ctx.fillText('The Harbour Lights', u * 9.2, u * 7);
  });
  const allSlips = [clipSlip, noteSlips[0], noteSlips[1], fileCard, bubbleSlip, callCard, albumCard, fileCard2, fileCard3];
  for (const s of allSlips) scene.add(s.group);

  // ---------------------------------------------------------------- tags (DOM labels that follow the scene)
  const tags = {};
  const mkTag = (id, title, sub) => { const el = document.createElement('div'); el.className = 'tag'; el.innerHTML = `<b>${title}</b>${sub}`; tagsEl.append(el); tags[id] = el; };
  mkTag('plot0', 'Your PC', 'Windows');
  mkTag('plot1', 'Your phone', 'Android, any brand');
  mkTag('plot2', 'Your tablet', 'another maker again');
  mkTag('laptop', 'Laptop', 'Linux, next');

  // ---------------------------------------------------------------- glass painting
  const warmCanvas = document.createElement('canvas'); warmCanvas.width = 1024; warmCanvas.height = 576;
  const live = document.createElement('canvas');
  live.width = Math.round(720 * scale); live.height = Math.round(1570 * scale);
  live.getContext('2d', { willReadFrequently: true });
  const tiny = document.createElement('canvas'); tiny.width = tiny.height = 6;
  const tctx = tiny.getContext('2d', { willReadFrequently: true });
  function luminance(c) {
    tctx.clearRect(0, 0, 6, 6); tctx.drawImage(c, 0, 0, 6, 6);
    const d = tctx.getImageData(0, 0, 6, 6).data; let r = 0, g = 0, b = 0;
    for (let i = 0; i < d.length; i += 4) { r += d[i]; g += d[i + 1]; b += d[i + 2]; }
    const n = d.length / 4; return { r: r / n / 255, g: g / n / 255, b: b / n / 255 };
  }
  const REPAINT_MS = tier === 'high' ? 0 : 90;
  let pendingPaint = false;
  function paintGlass(dev, spec) {
    const g = dev.glass;
    const keyStr = JSON.stringify(spec, (k, v) => (typeof v === "number" ? Math.round(v * 32) / 32 : v)) + theme; // screen states move in 32 steps: enough for the eye, few texture uploads
    if (keyStr === g.key) return false;
    // On slower devices a screen repaints at most every REPAINT_MS while it keeps changing; the frame
    // loop keeps running until the last state is painted.
    const now = performance.now(), kind = spec.screen || (spec.face && spec.face.mode);
    if (REPAINT_MS && kind === g.kind && now - (g.at || 0) < REPAINT_MS) { pendingPaint = true; return false; }
    g.key = keyStr; g.kind = kind; g.at = now;
    let slot = null;
    if (spec.screen) {
      const st = { ...spec.state };
      if (st.live === true) st.live = live;
      const r = paintScreen(g.canvas, spec.screen, st, theme);
      slot = r && r.slot;
      if (spec.pointer && slot) drawPointer(g.canvas, slot, spec.pointer);
    } else {
      const f = { ...spec.face };
      if (f.live === true) f.live = live;
      paintFace(g.canvas, f);
    }
    g.tex.needsUpdate = true;
    // the screen's light follows what it shows; sampled when the kind of content changes, not every frame
    const lumKey = (spec.screen || (spec.face && spec.face.mode)) + theme + (spec.face && spec.face.wake > 0.05 ? 'w' : '');
    if (lumKey !== g.lumKey) { g.lumKey = lumKey; g.lum = luminance(g.canvas); }
    return true;
  }
  // The pointer over the live screen: a fingertip in touch mode (DESIGN 5.4), with the press ripple.
  function drawPointer(c, slot, p) {
    const ctx = c.getContext('2d');
    const s = c.width / 1024;
    const x = slot.x + p.x * slot.w, y = slot.y + p.y * slot.h;
    ctx.save();
    if (p.press) { ctx.fillStyle = `rgba(255,255,255,${0.35 * (1 - p.press)})`; ctx.beginPath(); ctx.arc(x, y, (17 + p.press * 30) * s, 0, Math.PI * 2); ctx.fill(); }
    ctx.fillStyle = 'rgba(255,255,255,.42)'; ctx.strokeStyle = 'rgba(20,20,22,.55)'; ctx.lineWidth = 1.5 * s;
    ctx.beginPath(); ctx.arc(x, y, 17 * s * (p.down ? 0.86 : 1), 0, Math.PI * 2); ctx.fill(); ctx.stroke();
    ctx.restore();
  }

  // ---------------------------------------------------------------- theme
  let theme = initialTheme;
  function setTheme(t) {
    theme = t;
    const dark = t === 'dark';
    themeMaterials(M, t);
    desk.setTheme(t);
    if (scene.environment) scene.environment.dispose();
    scene.environment = makeEnvironment(renderer, t);
    scene.environmentIntensity = dark ? 0.4 : 0.5;
    hemi.intensity = dark ? 0.22 : 0.32;
    hemi.groundColor.set(dark ? 0x0c0c0e : 0xcfc9bd);
    key.intensity = dark ? 0.32 : 0.78;
    key.color.set(dark ? 0xd8deea : 0xfff6ea);
    rim.intensity = dark ? 1.7 : 0; rim2.intensity = dark ? 1.7 : 0;
    rim.color.set(0xe4e8f2);
    renderer.toneMappingExposure = dark ? 1.15 : 1.0;
    wallMat.color.set(dark ? 0x5a5a60 : 0xf4f3ef);
    const tints = dark ? [0x1d2027, 0x241f1a, 0x1b221d] : [0xdde1e8, 0xebe2d6, 0xdde5dc];
    plots.forEach((P, i) => P.floorMat.color.set(tints[i]));
    linkMat.color.set(dark ? 0x7d97ff : 0x2f5bff);
    nodeMat.color.copy(linkMat.color); pulseMat.color.copy(linkMat.color);
    lp.mat.color.set(dark ? 0x9c9a93 : 0x737168);
    contact.setOpacity(dark ? 0.85 : 0.7);
    for (const s of allSlips) { s.last = ''; s.edge.color.set(dark ? 0x2d2d30 : 0xffffff); s.setGlow(dark ? 0.8 : 0.12); }
    for (const d of [pc, ph, tb]) d.glass.setHalo(dark ? 1 : 0);
    for (const d of [pc, ph, tb]) d.glass.key = '';
    needs = true;
  }

  // ---------------------------------------------------------------- camera framing
  // A view frames a box of the world into a region of the screen (fractions), from an azimuth and elevation.
  const tmpCam = new THREE.PerspectiveCamera();
  function solve(view, W, H) {
    const b = view.box;
    const c = v3.set((b[0] + b[3]) / 2, (b[1] + b[4]) / 2, (b[2] + b[5]) / 2).clone();
    const az = THREE.MathUtils.degToRad(view.az), el = THREE.MathUtils.degToRad(view.el);
    const dir = new THREE.Vector3(Math.cos(el) * Math.sin(az), Math.sin(el), Math.cos(el) * Math.cos(az));
    const R = view.region;
    const fov = view.fov || 24;
    tmpCam.fov = fov; tmpCam.aspect = W / H; tmpCam.near = 1; tmpCam.far = 6000; tmpCam.updateProjectionMatrix();
    const corners = [];
    for (let i = 0; i < 8; i++) corners.push(new THREE.Vector3(i & 1 ? b[3] : b[0], i & 2 ? b[4] : b[1], i & 4 ? b[5] : b[2]));
    let dist = Math.hypot(b[3] - b[0], b[4] - b[1], b[5] - b[2]) * 1.4;
    let cx = 0, cy = 0;
    for (let it = 0; it < 9; it++) {
      tmpCam.position.copy(c).addScaledVector(dir, dist); tmpCam.lookAt(c); tmpCam.updateMatrixWorld();
      let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
      for (const p of corners) { v3b.copy(p).project(tmpCam); x0 = Math.min(x0, v3b.x); x1 = Math.max(x1, v3b.x); y0 = Math.min(y0, v3b.y); y1 = Math.max(y1, v3b.y); }
      const needW = (x1 - x0) / ((R[2] - R[0]) * 2 * (1 - (view.pad ?? 0.06)));
      const needH = (y1 - y0) / ((R[3] - R[1]) * 2 * (1 - (view.pad ?? 0.06)));
      const k = Math.max(needW, needH);
      dist *= k;
      cx = (x0 + x1) / 2; cy = (y0 + y1) / 2;
    }
    // shift so the box's centre lands on the region's centre (NDC; region y measured from the top)
    const rx = (R[0] + R[2]) - 1, ry = 1 - (R[1] + R[3]);
    return { pos: c.clone().addScaledVector(dir, dist), target: c.clone(), ox: (cx - rx) * W / 2, oy: -(cy - ry) * H / 2, fov };
  }
  const mixCam = (a, b, t) => ({ pos: a.pos.clone().lerp(b.pos, t), target: a.target.clone().lerp(b.target, t), ox: lerp(a.ox, b.ox, t), oy: lerp(a.oy, b.oy, t), fov: lerp(a.fov, b.fov, t) });
  function applyCam(s, W, H, par) {
    camera.fov = s.fov; camera.aspect = W / H;
    camera.position.copy(s.pos);
    if (par) {
      // pointer parallax: orbit a little around the target
      const off = s.pos.clone().sub(s.target);
      off.applyAxisAngle(new THREE.Vector3(0, 1, 0), par.x * 0.022);
      const side = new THREE.Vector3().crossVectors(off, new THREE.Vector3(0, 1, 0)).normalize();
      off.applyAxisAngle(side, par.y * 0.014);
      camera.position.copy(s.target).add(off);
    }
    camera.lookAt(s.target);
    camera.setViewOffset(W, H, s.ox, s.oy, W, H);
    camera.updateProjectionMatrix();
  }

  // ---------------------------------------------------------------- apply a story state
  const casters = new Set();
  let lastCasterKey = '';
  let needs = true, built = false;
  function boxOf(names, pad = 0) {
    const b = new THREE.Box3();
    for (const n of names) {
      if (Array.isArray(n)) { b.expandByPoint(v3.set(n[0], n[1], n[2])); continue; }
      const d = devices[n] || (n === 'pcGlass' ? pc.glass.face : null);
      if (!d) continue;
      const obj = d.body || d;
      obj.updateMatrixWorld(true);
      b.expandByObject(obj.isObject3D ? obj : d.group);
    }
    return [b.min.x - pad, b.min.y - pad, b.min.z - pad, b.max.x + pad, b.max.y + pad, b.max.z + pad];
  }

  function apply(S) {
    // devices: position, lift, rock, shake
    for (const k of ['pc', 'phone', 'tablet']) {
      const d = devices[k], st = S[k];
      d.group.position.set(st.x, st.y || 0, st.z);
      d.group.visible = st.visible !== false;
      d.body.position.y = st.lift || 0;
      d.body.rotation.z = st.rock || 0;
      if (d.tilt) d.tilt.rotation.z = st.shake || 0;
    }
    lp.group.position.set(S.laptop.x, 0, S.laptop.z);
    lp.group.visible = S.laptop.o > 0.01;
    lp.mat.opacity = S.laptop.o;
    lp.body.position.y = S.laptop.lift || 0;
    // walls and plots
    plots.forEach((P, i) => {
      P.g.position.set(LAYOUT.plots[i][0], 0, LAYOUT.plots[i][1]);
      P.walls.forEach((w, j) => { const s = Math.max(0.0001, S.walls[i * 4 + j]); w.scale.y = s; w.visible = s > 0.003; });
      P.floorMat.opacity = S.plotTint;
      P.floor.visible = S.plotTint > 0.003;
    });
    // contact shadows re-render when anything that casts moved
    // (where things stand, not how they lift or rock: those small moves keep the last soft shadow)
    const ck = [S.pc.x, S.pc.z, S.phone.x, S.phone.z, S.tablet.x, S.tablet.z].map((v) => Math.round(v * 2)).join() + S.walls.map((w) => Math.round(w * 25)).join();
    if (ck !== lastCasterKey) { lastCasterKey = ck; contactDirty = true; }
    // glass
    paintGlass(pc, S.pc.glass); paintGlass(ph, S.phone.glass); paintGlass(tb, S.tablet.glass);
    if (S.liveState) {
      const k = JSON.stringify(S.liveState);
      if (k !== live.dataset.k) { live.dataset.k = k; paintScreen(live, 'phone-live', S.liveState, theme); ph.glass.key = ''; pc.glass.key = ''; paintGlass(ph, S.phone.glass); paintGlass(pc, S.pc.glass); }
    }
    // the screens light the desk, in proportion to what they show
    const dark = theme === 'dark';
    for (const [d, base] of [[pc, dark ? 11 : 2.2], [ph, dark ? 9 : 1.6], [tb, dark ? 10 : 1.8]]) {
      const L = d.glass.lum || { r: 0.1, g: 0.1, b: 0.1 };
      const m = Math.max(L.r, L.g, L.b, 0.02);
      d.glass.light.color.setRGB(L.r / m, L.g / m, L.b / m);
      d.glass.light.intensity = base * (0.12 + m) * (d.group.visible ? 1 : 0);
    }
    // arches, nodes, pulses
    if (!built && S.merge >= 1) { buildArches(); built = true; }
    if (built) {
      arches.forEach((a, i) => {
        const t = S.arches[i];
        a.mesh.visible = t > 0.001 && S.merge >= 1;
        a.mesh.geometry.setDrawRange(0, Math.floor((a.count / 3) * t) * 3);
        a.pulses.forEach((p, j) => {
          const u = (S.pulse + j / 3 + i * 0.17) % 1;
          p.visible = S.pulseOn > 0.01 && a.mesh.visible;
          if (p.visible) { a.curve.getPointAt(i === 1 ? 1 - u : u, p.position); p.scale.setScalar(S.pulseOn * (0.6 + Math.sin(u * Math.PI) * 0.6)); }
        });
      });
      linkMat.opacity = S.archAlpha;
    }
    for (const [k, n] of Object.entries(nodes)) { const s = S.nodes[k] || 0; n.visible = s > 0.002 && built; n.scale.setScalar(Math.max(0.0001, s)); }
    // slips
    const slips = allSlips;
    S.slips.forEach((st, i) => {
      const s = slips[i];
      if (!st || st.o <= 0.003) { s.setOpacity(0); return; }
      s.paint(theme);
      s.group.position.set(st.x, st.y, st.z);
      s.group.rotation.set(st.rx || 0, st.ry || 0, st.rz || 0);
      s.group.scale.setScalar(st.s || 1);
      s.setOpacity(st.o);
    });
  }

  // world points for the story (glass centres, device tops)
  function glassCenter(dev, out = new THREE.Vector3()) { dev.glass.face.updateMatrixWorld(true); return dev.glass.face.getWorldPosition(out); }

  // ---------------------------------------------------------------- frame
  let W = 0, H = 0, layoutMode = 'wide';
  function resize() {
    const r = canvas.getBoundingClientRect();
    if (r.width === W && r.height === H) return false;
    W = r.width; H = r.height;
    renderer.setSize(W, H, false);
    layoutMode = innerWidth <= 760 || innerWidth / innerHeight < 0.9 ? 'tall' : 'wide';
    return true;
  }
  const par = { x: 0, y: 0, tx: 0, ty: 0, vx: 0, vy: 0 };
  let hovered = null, hoverLift = { pc: 0, phone: 0, tablet: 0 }, hoverVel = { pc: 0, phone: 0, tablet: 0 };
  const ray = new THREE.Raycaster();
  function pointer(nx, ny, inside) {
    par.tx = inside ? nx : 0; par.ty = inside ? ny : 0;
    hovered = null;
    if (inside && built !== null) {
      ray.setFromCamera({ x: nx, y: -ny }, camera);
      const hits = ray.intersectObjects([pc.body, ph.body, tb.body], true);
      if (hits.length) { let o = hits[0].object; while (o && !hovered) { for (const k of ['pc', 'phone', 'tablet']) if (devices[k].body === o) hovered = k; o = o.parent; } }
    }
    needs = true;
  }

  let lastT = performance.now(), frames = [];
  const state = { copyAlpha: 1 };
  const timing = []; timing.max = []; timing.slow = 0;
  function render(progress, t, layout, intro) {
    const now = performance.now();
    const dt = Math.min(0.05, (now - lastT) / 1000); lastT = now;
    let moving = false;
    // springs for parallax and hover lift
    const sp = (x, v, target, k = 120) => { const c = 2 * Math.sqrt(k); const a = -k * (x - target) - c * v; v += a * dt; x += v * dt; return [x, v]; };
    [par.x, par.vx] = sp(par.x, par.vx, par.tx); [par.y, par.vy] = sp(par.y, par.vy, par.ty);
    if (Math.abs(par.x - par.tx) > 1e-3 || Math.abs(par.y - par.ty) > 1e-3) moving = true;
    for (const k of ['pc', 'phone', 'tablet']) {
      [hoverLift[k], hoverVel[k]] = sp(hoverLift[k], hoverVel[k], hovered === k ? 1 : 0, 260);
      if (Math.abs(hoverLift[k] - (hovered === k ? 1 : 0)) > 1e-3) moving = true;
    }
    const T0 = performance.now();
    const S = story(progress, t, { glassOff, layout, theme, intro });
    const T1 = performance.now();
    for (const k of ['pc', 'phone', 'tablet']) S[k].lift = (S[k].lift || 0) + hoverLift[k] * (k === 'pc' ? 0.5 : 0.9);
    apply(S);
    const T2 = performance.now();
    // camera
    const a = solve(S.view.from, W, H), b = solve(S.view.to, W, H);
    const cam = mixCam(a, b, S.view.t);
    if (S.view.drift) cam.pos.lerp(cam.target, S.view.drift);
    applyCam(cam, W, H, layout === 'wide' ? { x: par.x, y: par.y } : null);
    // tags
    for (const [id, tg] of Object.entries(S.tags)) {
      const el = tags[id];
      if (!tg || tg.o <= 0.01) { el.style.opacity = 0; continue; }
      v3.set(tg.x, tg.y, tg.z).project(camera);
      let x = (v3.x * 0.5 + 0.5) * W, y = (-v3.y * 0.5 + 0.5) * H;
      x = clamp(x, el.offsetWidth / 2 + 12, W - el.offsetWidth / 2 - 12);
      el.style.transform = `translate3d(${x.toFixed(1)}px, ${y.toFixed(1)}px, 0) translateX(-50%)`;
      el.style.opacity = tg.o.toFixed(3);
    }
    if (contactDirty) {
      casters.clear();
      for (const d of [pc, ph, tb]) d.group.traverse((o) => { if (o.isMesh && o.castShadow) casters.add(o); });
      for (const P of plots) for (const w of P.walls) w.traverse((o) => { if (o.isMesh && w.visible) casters.add(o); });
      contact.update(scene, casters);
      contactDirty = false;
    }
    const t0 = performance.now();
    renderer.render(scene, camera);
    { const row = [T1 - T0, T2 - T1, t0 - T2, performance.now() - t0]; timing.push(row); if (timing.length > 60) timing.shift(); row.forEach((v, k) => { timing.max[k] = Math.max(timing.max[k] || 0, v); }); if (row[1] + row[3] > 12) timing.slow++; }
    frames.push(performance.now() - t0);
    if (frames.length > 120) frames.shift();
    needs = false;
    state.copyAlpha = S.copyAlpha;
    const more = pendingPaint; pendingPaint = false;
    return moving || S.continuous || more;
  }

  function setDpr(v) { dpr = v; renderer.setPixelRatio(dpr); W = 0; resize(); }
  return {
    renderer, render, resize, setTheme, pointer, setDpr,
    get dpr() { return dpr; }, get maxDpr() { return maxDpr; },
    stats: () => ({ cpuAvg: frames.reduce((x, y) => x + y, 0) / (frames.length || 1), cpuWorst: Math.max(0, ...frames), dpr, gl: renderer.getContext().getParameter(renderer.getContext().VERSION) }),
    layout: () => layoutMode,
    state, timing, scene,
    // Build the app screens' caches one at a time, between frames, so loading never blocks for long.
    async warm(yieldFn) { for (const id of ['pc-pair', 'pc-device', 'pc-mirror', 'pc-messages', 'pc-call', 'pc-media', 'pc-files']) { paintScreen(warmCanvas, id, {}, theme); await yieldFn(); } },
    // Compile every shader before the first frame, off the main thread where the browser can.
    // Compile the shaders one object at a time and upload the textures one by one, yielding between, so
    // building the desk never blocks the page for long.
    async compile(progress, layout, yieldFn) {
      const S = story(progress, 99, { glassOff, layout, theme, intro: false });
      apply(S);
      const a = solve(S.view.from, W || 1, H || 1);
      applyCam(a, W || 1, H || 1, null);
      // one asynchronous compile of everything (the browser links the programs in parallel where it can)
      if (renderer.compileAsync) await renderer.compileAsync(scene, camera); else renderer.compile(scene, camera);
      await yieldFn();
      const texs = new Set();
      scene.traverse((o) => { if (o.isMesh) for (const m of (Array.isArray(o.material) ? o.material : [o.material])) for (const t of [m.map, m.emissiveMap, m.roughnessMap]) if (t) texs.add(t); });
      for (const t of texs) { renderer.initTexture(t); await yieldFn(); }
    },
    dispose() { renderer.dispose(); contact.dispose(); },
  };
}
