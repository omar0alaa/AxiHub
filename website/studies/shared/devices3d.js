// AxiHub website: the devices as real-time 3D objects, modelled procedurally from the app's model specs
// (millimetres measured from real products; generic versions only, no brand marks). 1 unit = 1 cm.
// Each device is a Group standing on the desk at y = 0, facing +z. Its glass carries a face (faces.js)
// as a canvas texture, so the face is the same drawing the app uses.
import * as THREE from 'three';
import { paintFace } from './faces.js';

// The app's square-root scale (DESIGN.md 3.1), softened a little for perspective: a phone stays a phone
// next to a monitor without the monitor dwarfing it.
export const displayScale = (diagCm, ref = 84) => Math.pow(ref / diagCm, 0.42);

function roundedRectShape(w, h, r, rb = r) {
  const s = new THREE.Shape();
  const x = -w / 2, y = -h / 2;
  s.moveTo(x + rb, y);
  s.lineTo(x + w - rb, y);
  s.quadraticCurveTo(x + w, y, x + w, y + rb);
  s.lineTo(x + w, y + h - r);
  s.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
  s.lineTo(x + r, y + h);
  s.quadraticCurveTo(x, y + h, x, y + h - r);
  s.lineTo(x, y + rb);
  s.quadraticCurveTo(x, y, x + rb, y);
  return s;
}
// A slab with rounded corners in its face plane and softly bevelled edges, centred on its origin.
export function slab(w, h, d, r, bevel = 0.12, rb) {
  const bv = Math.min(bevel, d / 2 - 0.01);
  const g = new THREE.ExtrudeGeometry(roundedRectShape(w - bv * 2, h - bv * 2, Math.max(0.01, r - bv), rb != null ? Math.max(0.01, rb - bv) : undefined), {
    depth: d - bv * 2, bevelEnabled: true, bevelThickness: bv, bevelSize: bv, bevelSegments: 3, curveSegments: 10,
  });
  g.translate(0, 0, -(d - bv * 2) / 2);
  return g;
}
// A flat rounded rectangle with UVs normalised to 0..1 (for the glass).
export function roundedPlane(w, h, r) {
  const g = new THREE.ShapeGeometry(roundedRectShape(w, h, r), 12);
  const uv = g.attributes.uv, pos = g.attributes.position;
  for (let i = 0; i < uv.count; i++) uv.setXY(i, pos.getX(i) / w + 0.5, pos.getY(i) / h + 0.5);
  return g;
}

export function materials(theme) {
  const dark = theme === 'dark';
  const m = {
    graphite: new THREE.MeshStandardMaterial({ color: dark ? 0x3a3c41 : 0x2a2b2e, metalness: 0.55, roughness: 0.36 }),
    graphiteHi: new THREE.MeshStandardMaterial({ color: dark ? 0x5a5d63 : 0x4a4c51, metalness: 0.6, roughness: 0.3 }),
    carbon: new THREE.MeshStandardMaterial({ color: dark ? 0x2e2e31 : 0x1d1d1f, metalness: 0.15, roughness: 0.55 }),
    alu: new THREE.MeshStandardMaterial({ color: dark ? 0x8e9196 : 0xc9cbce, metalness: 0.85, roughness: 0.3 }),
    black: new THREE.MeshStandardMaterial({ color: 0x050506, metalness: 0, roughness: 0.25 }),
    led: new THREE.MeshBasicMaterial({ color: 0xe8eaed }),
    vent: new THREE.MeshStandardMaterial({ color: 0x0e0e10, roughness: 0.8 }),
    deck: new THREE.MeshStandardMaterial({ color: dark ? 0x202022 : 0x141415, roughness: 0.7 }),
    paper: new THREE.MeshStandardMaterial({ color: dark ? 0x2d2d30 : 0xffffff, roughness: 0.85 }),
  };
  return m;
}

// The glass: the face painted on a canvas, shown as emitted light under a glossy coat that catches the room.
function makeGlass(w, h, r, pxW) {
  const canvas = document.createElement('canvas');
  canvas.width = Math.round(pxW);
  canvas.height = Math.round(pxW * h / w);
  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 8;
  // Unlit: the glass shows the face exactly as painted (its faint reflection is painted too, as in the app).
  const mat = new THREE.MeshBasicMaterial({ map: tex, toneMapped: false });
  const mesh = new THREE.Mesh(roundedPlane(w, h, r), mat);
  const api = {
    mesh, canvas, tex, face: {},
    paint(face) { api.face = face; paintFace(canvas, face); tex.needsUpdate = true; },
  };
  return api;
}

const shadowed = (o) => { o.traverse((c) => { if (c.isMesh) { c.castShadow = true; c.receiveShadow = true; } }); return o; };

// ------------------------------------------------------------------ the desktop: monitor, stand, tower
export function desktop(M) {
  const g = new THREE.Group();
  const W = 61.2, H = 36.2, D = 2.0;
  const neckH = 10.4, footH = 1.1;
  const monY = footH + neckH * 0.55 + H / 2;
  const frame = new THREE.Mesh(slab(W, H, D, 0.5, 0.18), M.carbon);
  frame.position.set(0, monY, 0);
  const back = new THREE.Mesh(slab(W * 0.66, H * 0.6, 3.2, 3, 0.8), M.carbon);
  back.position.set(0, monY - 1.5, -2.2);
  const neck = new THREE.Mesh(slab(4.4, neckH + 8, 1.6, 0.6, 0.3), M.alu);
  neck.position.set(0, footH + (neckH + 8) / 2 - 1, -4.2);
  const foot = new THREE.Mesh(slab(23, 17, footH, 2.2, 0.35), M.alu);
  foot.rotation.x = -Math.PI / 2; foot.position.set(0, footH / 2, -3.5);
  const tower = new THREE.Mesh(slab(17.2, 37.2, 40, 0.6, 0.3), M.carbon);
  tower.position.set(W / 2 - 7.8 + 8.6, 37.2 / 2, -24);
  const led = new THREE.Mesh(new THREE.CircleGeometry(0.32, 20), M.led);
  led.position.set(tower.position.x, 37.2 - 1.8, tower.position.z + 20.02);
  const vent = new THREE.Group();
  for (let i = 0; i < 9; i++) {
    const v = new THREE.Mesh(new THREE.BoxGeometry(12.8, 0.18, 0.06), M.vent);
    v.position.set(tower.position.x, 3 + i * 0.6, tower.position.z + 20.03);
    vent.add(v);
  }
  const chin = new THREE.Mesh(new THREE.PlaneGeometry(1.8, 0.22), new THREE.MeshBasicMaterial({ color: 0x3a3a3d }));
  chin.position.set(0, monY - H / 2 + 1.0, D / 2 + 0.01);
  g.add(shadowed(new THREE.Group().add(frame, back, neck, foot, tower)), led, vent, chin);
  const sw = W - 1.4, sh = H - 0.7 - 1.9;
  const glass = makeGlass(sw, sh, 0.1, 1600);
  glass.mesh.position.set(0, monY + (1.9 - 0.7) / 2, D / 2 + 0.012);
  g.add(glass.mesh);
  return { group: g, glass, kind: 'pc', bbox: { w: W + 10, h: footH + neckH * 0.55 + H, d: 45 }, diag: 84, screenCenter: new THREE.Vector3(0, monY + 0.6, D / 2) };
}

// A slim aluminium easel the phone and tablet lean on, so they can stand on the desk like the app draws them.
function easel(M, w, lean, h) {
  const s = new THREE.Group();
  const base = new THREE.Mesh(slab(w, 6.5, 0.45, 0.6, 0.15), M.alu);
  base.rotation.x = -Math.PI / 2; base.position.set(0, 0.225, -1.6);
  const lip = new THREE.Mesh(slab(w, 0.9, 0.35, 0.15, 0.1), M.alu);
  lip.position.set(0, 0.85, 1.05);
  const arm = new THREE.Mesh(slab(w * 0.55, h, 0.4, 0.4, 0.12), M.alu);
  arm.rotation.x = -lean; arm.position.set(0, h / 2 * Math.cos(lean), -Math.sin(lean) * h / 2 - 1.2);
  s.add(base, lip, arm);
  return shadowed(s);
}

// ------------------------------------------------------------------ phone (portrait)
export function phone(M) {
  const g = new THREE.Group();
  const W = 7.2, H = 15.8, D = 0.85, lean = 0.2;
  const body = new THREE.Group();
  const frame = new THREE.Mesh(slab(W, H, D, 0.9, 0.22), M.graphite);
  const rim = new THREE.Mesh(slab(W - 0.06, H - 0.06, D + 0.02, 0.88, 0.05), M.graphiteHi);
  rim.scale.set(1, 1, 0.5);
  body.add(rim, frame);
  // side buttons: power and volume on the right
  for (const [y, h] of [[3.8, 1.2], [1.6, 2.0]]) {
    const b = new THREE.Mesh(slab(0.28, h, 0.4, 0.12, 0.08), M.graphiteHi);
    b.position.set(W / 2 + 0.08, y, 0); body.add(b);
  }
  shadowed(body);
  const sw = W - 0.44, sh = H - 0.52 - 0.56;
  const glass = makeGlass(sw, sh, 0.74, 640);
  glass.mesh.position.set(0, (0.56 - 0.52) / 2, D / 2 + 0.006);
  const punch = new THREE.Mesh(new THREE.CircleGeometry(0.16, 24), M.black);
  punch.position.set(0, H / 2 - 0.5, D / 2 + 0.012);
  body.add(glass.mesh, punch);
  body.position.set(0, H / 2 + 0.55, 0.2);
  body.rotation.x = -lean;
  // pivot at the bottom edge so leaning keeps it on the easel's lip
  const pivot = new THREE.Group();
  body.position.y = H / 2;
  pivot.add(body);
  pivot.rotation.x = -lean; body.rotation.x = 0;
  pivot.position.set(0, 0.55, 0.5);
  g.add(easel(M, 5.4, lean, H * 0.55), pivot);
  return { group: g, body: pivot, glass, kind: 'phone', bbox: { w: W, h: H, d: 7 }, diag: 17.4, screenCenter: new THREE.Vector3(0, H / 2, D / 2) };
}

// ------------------------------------------------------------------ tablet (landscape)
export function tablet(M) {
  const g = new THREE.Group();
  const W = 24.8, H = 17.2, D = 0.65, lean = 0.24;
  const body = new THREE.Group();
  const frame = new THREE.Mesh(slab(W, H, D, 1.0, 0.18), M.graphite);
  body.add(frame);
  for (const [x, w] of [[-W / 2 + 3, 1.4], [W / 2 - 4.6, 2.2]]) {
    const b = new THREE.Mesh(slab(w, 0.28, 0.32, 0.12, 0.08), M.graphiteHi);
    b.position.set(x, H / 2 + 0.06, 0); body.add(b);
  }
  shadowed(body);
  const sw = W - 1.52, sh = H - 1.52;
  const glass = makeGlass(sw, sh, 0.4, 1280);
  glass.mesh.position.set(0, 0, D / 2 + 0.006);
  const cam = new THREE.Mesh(new THREE.CircleGeometry(0.12, 20), M.black);
  cam.position.set(0, H / 2 - 0.38, D / 2 + 0.008);
  body.add(glass.mesh, cam);
  const pivot = new THREE.Group();
  body.position.y = H / 2;
  pivot.add(body);
  pivot.rotation.x = -lean;
  pivot.position.set(0, 0.55, 0.5);
  g.add(easel(M, 9, lean, H * 0.6), pivot);
  return { group: g, body: pivot, glass, kind: 'tablet', bbox: { w: W, h: H, d: 8 }, diag: 30, screenCenter: new THREE.Vector3(0, H / 2, D / 2) };
}

// ------------------------------------------------------------------ laptop (generic, aluminium)
export function laptop(M, opts = {}) {
  const g = new THREE.Group();
  const LW = 30.4, LH = 20.4, LD = 0.55, BW = 32.2, BH = 1.2, BD = 22;
  const base = new THREE.Mesh(slab(BW, BD, BH, 1.4, 0.3), M.alu);
  base.rotation.x = -Math.PI / 2; base.position.set(0, BH / 2, 0);
  const deck = new THREE.Mesh(new THREE.PlaneGeometry(BW - 3, BD * 0.42), M.deck);
  deck.rotation.x = -Math.PI / 2; deck.position.set(0, BH + 0.005, -BD / 2 + 1.5 + BD * 0.21);
  const pad = new THREE.Mesh(roundedPlane(11, 6.6, 0.6), new THREE.MeshStandardMaterial({ color: 0xb9bcc0, metalness: 0.7, roughness: 0.4 }));
  pad.rotation.x = -Math.PI / 2; pad.position.set(0, BH + 0.006, BD / 2 - 4.6);
  const lid = new THREE.Group();
  const lidFrame = new THREE.Mesh(slab(LW, LH, LD, 0.7, 0.15, 0.12), M.alu);
  lidFrame.position.y = LH / 2;
  lid.add(lidFrame);
  const sw = LW - 1.3, sh = LH - 0.9 - 1.3;
  const glass = makeGlass(sw, sh, 0.15, 1200);
  glass.mesh.position.set(0, LH / 2 + (1.3 - 0.9) / 2, LD / 2 + 0.006);
  const bez = new THREE.Mesh(roundedPlane(LW - 0.3, LH - 0.3, 0.6), M.black);
  bez.position.set(0, LH / 2, LD / 2 + 0.003);
  lid.add(bez, glass.mesh);
  lid.position.set(0, BH, -BD / 2 + 0.4);
  lid.rotation.x = -(opts.open != null ? opts.open : 0.22);
  shadowed(base); shadowed(lidFrame);
  g.add(base, deck, pad, lid);
  return { group: g, lid, glass, kind: 'laptop', bbox: { w: BW, h: LH + BH, d: BD }, diag: 38, screenCenter: new THREE.Vector3(0, LH / 2, 0) };
}

// A paper slip: the clipboard item or a notification travelling between devices. Its face is a canvas.
export function slip(M, w, h, draw, pxW = 900) {
  const canvas = document.createElement('canvas');
  canvas.width = pxW; canvas.height = Math.round(pxW * h / w);
  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace; tex.anisotropy = 8;
  const mat = new THREE.MeshStandardMaterial({ map: tex, roughness: 0.7, metalness: 0, transparent: true });
  const edge = new THREE.MeshStandardMaterial({ color: M.paper.color, roughness: 0.8, transparent: true });
  const r = Math.min(w, h) * 0.16;
  const body = new THREE.Mesh(slab(w, h, 0.16, r, 0.05), edge);
  const front = new THREE.Mesh(roundedPlane(w, h, r), mat);
  front.position.z = 0.081;
  const grp = new THREE.Group();
  grp.add(body, front);
  body.castShadow = true;
  const api = {
    group: grp, canvas, tex,
    paint(...a) { draw(canvas.getContext('2d'), canvas.width, canvas.height, ...a); tex.needsUpdate = true; },
    setOpacity(o) { mat.opacity = o; edge.opacity = o; grp.visible = o > 0.002; },
  };
  return api;
}

// The two shadows an object casts on the desk (DESIGN.md 3.5): a tight contact shadow and a wide ambient one.
let blobTex = null;
export function contactShadow(w, depth, strength = 1, dark = false) {
  if (!blobTex) {
    const c = document.createElement('canvas'); c.width = c.height = 128;
    const x = c.getContext('2d');
    const gr = x.createRadialGradient(64, 64, 0, 64, 64, 64);
    gr.addColorStop(0, 'rgba(0,0,0,1)'); gr.addColorStop(0.45, 'rgba(0,0,0,.55)'); gr.addColorStop(1, 'rgba(0,0,0,0)');
    x.fillStyle = gr; x.fillRect(0, 0, 128, 128);
    blobTex = new THREE.CanvasTexture(c);
  }
  const g = new THREE.Group();
  const mk = (sx, sz, op) => {
    const m = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.MeshBasicMaterial({ map: blobTex, transparent: true, opacity: op * strength, depthWrite: false, color: dark ? 0x000000 : 0x1c1a16 }));
    m.rotation.x = -Math.PI / 2; m.scale.set(sx, sz, 1); m.position.y = 0.02; m.renderOrder = -1;
    return m;
  };
  const contact = mk(w * 0.96, Math.max(depth * 0.9, w * 0.1), dark ? 0.75 : 0.42);
  const ambient = mk(w * 1.35, Math.max(depth * 1.8, w * 0.3), dark ? 0.45 : 0.2);
  g.add(ambient, contact);
  g.userData = { contact, ambient };
  return g;
}
