// AxiHub website: the 3D stage. One renderer, a room lit like a quiet studio, the desk, render on demand.
import * as THREE from 'three';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';

export const PALETTE = {
  light: { desk: 0xe0ded8, edge: 0xd2cfc8, lip: 0xf7f6f2, wall: 0xedece8 },
  dark: { desk: 0x1d1d1f, edge: 0x161617, lip: 0x2e2e31, wall: 0x111112 },
};

export function createStage(canvas, opts = {}) {
  const renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: 'high-performance' });
  const maxDpr = opts.maxDpr || (matchMedia('(pointer: coarse)').matches ? 1.5 : 1.75);
  renderer.setPixelRatio(Math.min(devicePixelRatio || 1, maxDpr));
  renderer.setClearColor(0x000000, 0);
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.NeutralToneMapping;
  renderer.toneMappingExposure = 1.0;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;

  const scene = new THREE.Scene();
  const pmrem = new THREE.PMREMGenerator(renderer);
  scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
  scene.environmentIntensity = 0.5;

  const camera = new THREE.PerspectiveCamera(opts.fov || 28, 1, 5, 4000);

  const hemi = new THREE.HemisphereLight(0xffffff, 0xd9d4ca, 0.62);
  const key = new THREE.DirectionalLight(0xfffaf2, 0.85);
  key.position.set(-70, 150, 110);
  key.castShadow = true;
  key.shadow.mapSize.set(2048, 2048);
  Object.assign(key.shadow.camera, { left: -140, right: 140, top: 120, bottom: -120, near: 10, far: 500 });
  key.shadow.bias = -0.0004;
  key.shadow.normalBias = 0.04;
  key.shadow.radius = 6;
  const fill = new THREE.DirectionalLight(0xe8eeff, 0.18);
  fill.position.set(120, 60, 140);
  const rim = new THREE.DirectionalLight(0xffffff, 0);
  rim.position.set(30, 90, -160);
  scene.add(hemi, key, key.target, fill, rim);

  // The desk: a slab whose top is y = 0, its back edge the horizon, its front edge a band at the bottom.
  const deskMat = new THREE.MeshStandardMaterial({ color: PALETTE.light.desk, roughness: 0.92, metalness: 0 });
  const edgeMat = new THREE.MeshStandardMaterial({ color: PALETTE.light.edge, roughness: 0.95 });
  const lipMat = new THREE.MeshBasicMaterial({ color: PALETTE.light.lip });
  const desk = new THREE.Group();
  const top = new THREE.Mesh(new THREE.BoxGeometry(1400, 4, opts.deskDepth || 150), [edgeMat, edgeMat, deskMat, edgeMat, edgeMat, edgeMat]);
  top.position.set(0, -2, (opts.deskFront || 70) - (opts.deskDepth || 150) / 2);
  top.receiveShadow = true;
  const lip = new THREE.Mesh(new THREE.BoxGeometry(1400, 0.25, 0.25), lipMat);
  lip.position.set(0, 0, (opts.deskFront || 70) - (opts.deskDepth || 150));
  desk.add(top, lip);
  if (!opts.noDesk) scene.add(desk);

  let theme = 'light';
  function setTheme(t) {
    theme = t;
    const P = PALETTE[t];
    deskMat.color.set(P.desk); edgeMat.color.set(P.edge); lipMat.color.set(P.lip);
    const dark = t === 'dark';
    hemi.intensity = dark ? 0.55 : 0.62;
    hemi.groundColor.set(dark ? 0x101012 : 0xd9d4ca);
    key.intensity = dark ? 0.7 : 0.85;
    fill.intensity = dark ? 0.12 : 0.18;
    rim.intensity = dark ? 1.6 : 0;   // the rim light that keeps a black object's silhouette on a dark desk
    scene.environmentIntensity = dark ? 0.35 : 0.5;
  }

  let w = 0, h = 0;
  function resize() {
    const r = canvas.getBoundingClientRect();
    if (r.width === w && r.height === h) return false;
    w = r.width; h = r.height;
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    return true;
  }

  // Frame-time measurement for the report: rolling average and worst of the last 120 frames.
  const times = [];
  function render() {
    const t0 = performance.now();
    renderer.render(scene, camera);
    times.push(performance.now() - t0);
    if (times.length > 120) times.shift();
  }
  const stats = () => ({ avgCpuMs: times.reduce((a, b) => a + b, 0) / (times.length || 1), worstCpuMs: Math.max(0, ...times) });

  return { renderer, scene, camera, key, desk, deskMat, setTheme, resize, render, stats, size: () => ({ w, h }), get theme() { return theme; } };
}

// Aim a camera from a view: target, azimuth and elevation (degrees), distance, and a screen shift
// (fractions of the viewport) that moves the subject without changing the perspective.
export function aim(camera, v, W, H) {
  const az = THREE.MathUtils.degToRad(v.az), el = THREE.MathUtils.degToRad(v.el);
  camera.position.set(
    v.tx + v.dist * Math.cos(el) * Math.sin(az),
    v.ty + v.dist * Math.sin(el),
    v.tz + v.dist * Math.cos(el) * Math.cos(az));
  camera.lookAt(v.tx, v.ty, v.tz);
  if (v.fov && camera.fov !== v.fov) { camera.fov = v.fov; }
  camera.setViewOffset(W, H, -(v.sx || 0) * W, -(v.sy || 0) * H, W, H);
  camera.updateProjectionMatrix();
}
export function mixView(a, b, t) {
  const o = {};
  for (const k of Object.keys(a)) o[k] = a[k] + ((b[k] ?? a[k]) - a[k]) * t;
  return o;
}
