// The devices as real-time objects, modelled in code from the app's generic millimetre specs (no brand
// marks). 1 unit = 1 cm. Each device stands on the desk at y = 0 facing +z, and has:
//   group  - placed on the desk by the story
//   body   - what lifts, hops and rocks (pivot at its base)
//   glass  - the screen: a canvas painted with a face or an app screen, under a glass cover that reflects
//            the studio (fresnel, a highlight that moves with the camera)
//   light  - a rect area light in front of the glass, so the screen lights the desk and its neighbours
import * as THREE from 'three';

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
// A slab: rounded corners in its face plane, softly bevelled edges, centred on its origin.
export function slab(w, h, d, r, bevel = 0.12, rb, segs = 4) {
  const bv = Math.min(bevel, d / 2 - 0.01, Math.min(w, h) / 2 - 0.02);
  const g = new THREE.ExtrudeGeometry(roundedRectShape(w - bv * 2, h - bv * 2, Math.max(0.01, r - bv), rb != null ? Math.max(0.01, rb - bv) : undefined), {
    depth: Math.max(0.001, d - bv * 2), bevelEnabled: true, bevelThickness: bv, bevelSize: bv, bevelSegments: segs, curveSegments: 12,
  });
  g.translate(0, 0, -(d - bv * 2) / 2);
  g.computeVertexNormals();
  return g;
}
export function roundedPlane(w, h, r) {
  const g = new THREE.ShapeGeometry(roundedRectShape(w, h, r), 14);
  const uv = g.attributes.uv, pos = g.attributes.position;
  for (let i = 0; i < uv.count; i++) uv.setXY(i, pos.getX(i) / w + 0.5, pos.getY(i) / h + 0.5);
  return g;
}

export function makeMaterials() {
  const M = {
    graphite: new THREE.MeshPhysicalMaterial({ color: 0x2a2b2e, metalness: 0.75, roughness: 0.3, clearcoat: 0.35, clearcoatRoughness: 0.3 }),
    graphiteHi: new THREE.MeshPhysicalMaterial({ color: 0x55575c, metalness: 0.85, roughness: 0.22 }),
    bezel: new THREE.MeshPhysicalMaterial({ color: 0x0b0b0c, metalness: 0.0, roughness: 0.18, clearcoat: 1, clearcoatRoughness: 0.08 }),
    carbon: new THREE.MeshStandardMaterial({ color: 0x1d1d1f, metalness: 0.1, roughness: 0.55 }),
    plastic: new THREE.MeshStandardMaterial({ color: 0x202023, metalness: 0.0, roughness: 0.68 }),
    alu: new THREE.MeshPhysicalMaterial({ color: 0xc4c6c9, metalness: 1.0, roughness: 0.34, clearcoat: 0.2, clearcoatRoughness: 0.4 }),
    aluDark: new THREE.MeshPhysicalMaterial({ color: 0x9a9da2, metalness: 1.0, roughness: 0.42 }),
    black: new THREE.MeshStandardMaterial({ color: 0x030304, roughness: 0.35 }),
    led: new THREE.MeshBasicMaterial({ color: 0xf2f4f7 }),
    vent: new THREE.MeshStandardMaterial({ color: 0x0b0b0c, roughness: 0.9 }),
  };
  return M;
}
export function themeMaterials(M, theme) {
  const dark = theme === 'dark';
  M.graphite.color.set(dark ? 0x55585f : 0x2a2b2e);
  M.graphiteHi.color.set(dark ? 0x6a6d73 : 0x55575c);
  M.carbon.color.set(dark ? 0x45474d : 0x1d1d1f);
  M.bezel.color.set(dark ? 0x101012 : 0x0b0b0c);
  M.plastic.color.set(dark ? 0x44464c : 0x202023);
  M.alu.color.set(dark ? 0x8d9096 : 0xc4c6c9);
  M.alu.metalness = dark ? 0.35 : 1.0; M.alu.roughness = dark ? 0.5 : 0.34;
  M.aluDark.metalness = dark ? 0.35 : 1.0;
}

const shadowed = (o) => { o.traverse((c) => { if (c.isMesh) { c.castShadow = true; c.receiveShadow = true; } }); return o; };

let haloTex = null;
function haloTexture() {
  if (haloTex) return haloTex;
  const c = document.createElement('canvas'); c.width = 256; c.height = 256;
  const x = c.getContext('2d');
  x.filter = 'blur(26px)'; x.fillStyle = '#cfd8ff'; x.fillRect(56, 56, 144, 144);
  haloTex = new THREE.CanvasTexture(c); haloTex.colorSpace = THREE.SRGBColorSpace;
  return haloTex;
}
// The glass: the painted canvas (unlit, exactly as painted) under a cover that only adds reflections.
function makeGlass(w, h, r, pxW, opts = {}) {
  const canvas = document.createElement('canvas');
  canvas.width = Math.round(pxW);
  canvas.height = Math.round(pxW * h / w);
  // a CPU-backed canvas: uploading it to WebGL then needs no read-back from the GPU
  canvas.getContext('2d', { willReadFrequently: true });
  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 8;
  // no mip chain: rebuilding one on every repaint was the main cost of a changing screen
  tex.generateMipmaps = false;
  tex.minFilter = THREE.LinearFilter;
  const face = new THREE.Mesh(roundedPlane(w, h, r), new THREE.MeshBasicMaterial({ map: tex, toneMapped: false }));
  const cover = new THREE.Mesh(roundedPlane(w, h, r), new THREE.MeshPhysicalMaterial({
    color: 0x000000, metalness: 0, roughness: 0.04, ior: 1.52, specularIntensity: 1,
    transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, envMapIntensity: opts.reflect ?? 1.1,
  }));
  cover.position.z = 0.012;
  cover.renderOrder = 2;
  const group = new THREE.Group();
  group.add(face, cover);
  // a soft halo of the screen's own light around the glass, only on the night desk
  const halo = new THREE.Mesh(new THREE.PlaneGeometry(w * 1.6, h + w * 0.6), new THREE.MeshBasicMaterial({ map: haloTexture(), transparent: true, opacity: 0, blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false }));
  halo.position.z = -opts.behind; halo.renderOrder = -2; halo.visible = false;
  group.add(halo);
  // the screen's own light on the desk and its neighbours
  const light = new THREE.RectAreaLight(0xdfe6ff, 0, w * 0.96, h * 0.96);
  light.position.z = 0.4;
  light.rotation.y = Math.PI;
  group.add(light);
  return { group, face, cover, canvas, tex, light, w, h, key: '', setHalo(v) { halo.visible = v > 0; halo.material.opacity = 0.26 * v; } };
}

// ------------------------------------------------------------------ the desktop: monitor, stand, tower
export function desktop(M, { px = 2048 } = {}) {
  const group = new THREE.Group(), body = new THREE.Group();
  const W = 60.6, H = 35.0, D = 1.2;
  const neckH = 10.4, footH = 1.0;
  const monY = footH + neckH * 0.55 + H / 2;
  const frame = new THREE.Mesh(slab(W, H, D, 0.55, 0.22), M.bezel);
  frame.position.set(0, monY, 0);
  // a thin aluminium edge around the glass catches the light and draws the monitor's outline
  const edge = new THREE.Mesh(slab(W + 0.35, H + 0.35, 1.0, 0.7, 0.3), M.alu);
  edge.position.set(0, monY, -0.25);
  const back = new THREE.Mesh(slab(W - 2, H - 2, 2.2, 1.2, 0.9), M.carbon);
  back.position.set(0, monY, -1.6);
  const hub = new THREE.Mesh(slab(16, 12, 2.6, 2.4, 1.0), M.carbon);
  hub.position.set(0, monY - 3, -3.4);
  // the stand: a slim leaning blade on a thin, rounded plate
  const neck = new THREE.Mesh(slab(5.2, neckH + 13, 0.9, 0.9, 0.4), M.alu);
  neck.rotation.x = -0.12;
  neck.position.set(0, footH + (neckH + 13) / 2 - 1.8, -5.4);
  const foot = new THREE.Mesh(slab(22, 15, 0.7, 7.5, 0.3), M.alu);
  foot.rotation.x = -Math.PI / 2; foot.position.set(0, 0.35, -4.6);
  // the tower: matte, behind the monitor on its right, with a power light and slatted front
  const TW = 17, TH = 35, TD = 36;
  const tower = new THREE.Group();
  const tb = new THREE.Mesh(slab(TW, TH, TD, 0.9, 0.5), M.plastic);
  tb.position.set(0, TH / 2, 0);
  const front = new THREE.Mesh(slab(TW - 1.2, TH - 1.2, 0.4, 0.5, 0.15), M.carbon);
  front.position.set(0, TH / 2, TD / 2 + 0.05);
  tower.add(tb, front);
  for (let i = 0; i < 14; i++) {
    const v = new THREE.Mesh(new THREE.BoxGeometry(TW - 4.6, 0.32, 0.2), M.vent);
    v.position.set(0, 3.2 + i * 1.15, TD / 2 + 0.3);
    tower.add(v);
  }
  const led = new THREE.Mesh(new THREE.CircleGeometry(0.34, 24), M.led);
  led.position.set(0, TH - 2.2, TD / 2 + 0.3);
  tower.add(led);
  tower.position.set(W / 2 - 3, 0, -30);
  const chin = new THREE.Mesh(new THREE.PlaneGeometry(1.8, 0.2), new THREE.MeshBasicMaterial({ color: 0x3a3a3d }));
  chin.position.set(0, monY - H / 2 + 0.5, D / 2 + 0.01);
  chin.visible = false;
  body.add(shadowed(new THREE.Group().add(edge, frame, back, hub, neck, foot, tower)), chin);
  const sw = 59.8, sh = 33.6;
  const glass = makeGlass(sw, sh, 0.12, px, { reflect: 0.9, behind: 4.2 });
  glass.group.position.set(0, monY + (1.0 - 0.4) / 2, D / 2 + 0.01);
  body.add(glass.group);
  group.add(body);
  return { kind: 'pc', group, body, glass, diag: 84, size: { w: W + 14, h: monY + H / 2, d: 50 }, top: monY + H / 2, led };
}

// A slim anodised aluminium stand for the phone and the tablet.
function stand(M, w, lean, h) {
  const s = new THREE.Group();
  const base = new THREE.Mesh(slab(w, 7.5, 0.5, 0.9, 0.2), M.alu);
  base.rotation.x = -Math.PI / 2; base.position.set(0, 0.25, -1.9);
  const lip = new THREE.Mesh(slab(w, 1.1, 0.5, 0.25, 0.2), M.alu);
  lip.position.set(0, 0.95, 1.1);
  const arm = new THREE.Mesh(slab(w * 0.5, h, 0.45, 0.6, 0.18), M.alu);
  arm.rotation.x = -lean; arm.position.set(0, h / 2 * Math.cos(lean), -Math.sin(lean) * h / 2 - 1.35);
  s.add(base, lip, arm);
  return shadowed(s);
}

function handheld(M, { W, H, D, corner, bezel, screenR, lean, buttons, px, kind, standW, standH, punch }) {
  const group = new THREE.Group(), body = new THREE.Group(), tilt = new THREE.Group();
  const inner = new THREE.Group();
  const frame = new THREE.Mesh(slab(W, H, D, corner, 0.26, undefined, 5), M.graphite);
  const front = new THREE.Mesh(roundedPlane(W - 0.18, H - 0.18, corner - 0.1), M.bezel);
  front.position.z = D / 2 + 0.002;
  inner.add(frame, front);
  for (const b of buttons) {
    const m = new THREE.Mesh(slab(b.w, b.h, 0.42, 0.12, 0.1), M.graphiteHi);
    m.position.set(b.x, b.y, 0);
    inner.add(m);
  }
  shadowed(inner);
  const sw = W - bezel.l - bezel.r, sh = H - bezel.t - bezel.b;
  const glass = makeGlass(sw, sh, screenR, px, { reflect: 1.15, behind: 1.6 });
  glass.group.position.set((bezel.l - bezel.r) / 2, (bezel.b - bezel.t) / 2, D / 2 + 0.006);
  inner.add(glass.group);
  if (punch) {
    const p = new THREE.Mesh(new THREE.CircleGeometry(punch.r, 28), M.black);
    p.position.set(0, H / 2 - punch.y, D / 2 + 0.03);
    inner.add(p);
  }
  inner.position.y = H / 2;
  tilt.add(inner);
  tilt.rotation.x = -lean;
  tilt.position.set(0, 0.6, 0.55);
  body.add(tilt);
  group.add(stand(M, standW, lean, standH), body);
  return { kind, group, body, tilt, glass, lean, size: { w: W, h: H, d: 8 } };
}

export function phone(M, { px = 720 } = {}) {
  const d = handheld(M, {
    kind: 'phone', W: 7.2, H: 15.8, D: 0.82, corner: 0.92, bezel: { l: 0.22, r: 0.22, t: 0.26, b: 0.28 }, screenR: 0.72, lean: 0.2,
    buttons: [{ x: 3.66, y: 3.8, w: 0.3, h: 1.3 }, { x: 3.66, y: 1.4, w: 0.3, h: 2.2 }], px, standW: 5.6, standH: 9, punch: { r: 0.16, y: 0.5 },
  });
  d.diag = 17.4; d.top = 15.8;
  return d;
}

export function tablet(M, { px = 1440 } = {}) {
  const d = handheld(M, {
    kind: 'tablet', W: 24.8, H: 17.2, D: 0.62, corner: 1.0, bezel: { l: 0.76, r: 0.76, t: 0.76, b: 0.76 }, screenR: 0.38, lean: 0.24,
    buttons: [{ x: -9.4, y: 8.62, w: 1.4, h: 0.3 }, { x: 8.0, y: 8.62, w: 2.2, h: 0.3 }], px, standW: 9.5, standH: 10.5,
  });
  const cam = new THREE.Mesh(new THREE.CircleGeometry(0.12, 20), M.black);
  cam.position.set(0, 17.2 / 2 - 0.38, 0.33);
  d.tilt.children[0].add(cam);
  d.diag = 30; d.top = 17.2;
  return d;
}

// The laptop, drawn the way the app draws a device that is not here yet: an outline only.
export function laptopGhost(color = 0x737168) {
  const group = new THREE.Group(), body = new THREE.Group();
  const LW = 30.4, LH = 20.4, BW = 32.2, BD = 22, BH = 1.2;
  const mat = new THREE.LineBasicMaterial({ color, transparent: true, opacity: 1 });
  const edges = (geo) => new THREE.LineSegments(new THREE.EdgesGeometry(geo, 25), mat);
  const base = edges(slab(BW, BD, BH, 1.4, 0.3, undefined, 2));
  base.rotation.x = -Math.PI / 2; base.position.y = BH / 2;
  const pad = edges(new THREE.PlaneGeometry(11, 6.6));
  pad.rotation.x = -Math.PI / 2; pad.position.set(0, BH + 0.02, BD / 2 - 4.6);
  const lid = new THREE.Group();
  const lf = edges(slab(LW, LH, 0.55, 0.7, 0.15, 0.12, 2));
  lf.position.y = LH / 2;
  const scr = edges(new THREE.PlaneGeometry(LW - 1.3, LH - 2.2));
  scr.position.set(0, LH / 2 + 0.2, 0.3);
  lid.add(lf, scr);
  lid.position.set(0, BH, -BD / 2 + 0.4);
  lid.rotation.x = -0.24;
  body.add(base, pad, lid);
  group.add(body);
  return { kind: 'laptop', group, body, mat, diag: 38, size: { w: BW, h: LH + BH, d: BD }, top: LH };
}

// A paper slip: the clipboard item, a notification, a file being carried. Its face is a canvas.
export function slip(w, h, draw, { pxW = 1024, r } = {}) {
  const canvas = document.createElement('canvas');
  canvas.width = pxW; canvas.height = Math.round(pxW * h / w);
  canvas.getContext('2d', { willReadFrequently: true });
  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace; tex.anisotropy = 8;
  // paper lit by the room, plus a little of its own glow so it still reads on the night desk
  const front = new THREE.MeshStandardMaterial({ map: tex, roughness: 0.72, metalness: 0, transparent: true, emissive: 0xffffff, emissiveMap: tex, emissiveIntensity: 0.12 });
  const edge = new THREE.MeshStandardMaterial({ color: 0xffffff, roughness: 0.8, transparent: true });
  const rr = r ?? Math.min(w, h) * 0.16;
  const bodyM = new THREE.Mesh(slab(w, h, 0.14, rr, 0.05, undefined, 2), edge);
  const faceM = new THREE.Mesh(roundedPlane(w, h, rr), front);
  faceM.position.z = 0.072;
  bodyM.castShadow = true;
  const group = new THREE.Group();
  group.add(bodyM, faceM);
  group.visible = false;
  return {
    group, canvas, tex, edge, w, h, last: '',
    paint(key, ...a) { if (key === this.last) return; this.last = key; draw(canvas.getContext('2d'), canvas.width, canvas.height, ...a); tex.needsUpdate = true; },
    setOpacity(o) { front.opacity = o; edge.opacity = o; group.visible = o > 0.003; },
    setGlow(v) { front.emissiveIntensity = v; },
  };
}
