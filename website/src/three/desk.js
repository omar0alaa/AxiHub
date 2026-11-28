// The desk: a real tabletop with rounded corners and a bevelled edge, its surface a fine procedural grain
// (paper-like by day, a low sheen at night that catches the screens' light).
import * as THREE from 'three';
import { slab } from './devices.js';

function grain(size = 512) {
  const c = document.createElement('canvas'); c.width = c.height = size;
  const x = c.getContext('2d');
  const img = x.createImageData(size, size);
  // value noise at two scales plus long faint fibres along x
  const rnd = (i) => { const s = Math.sin(i * 12.9898) * 43758.5453; return s - Math.floor(s); };
  for (let y = 0; y < size; y++) {
    const fibre = rnd(Math.floor(y / 3) + 7) * 0.5 + rnd(y + 3) * 0.5;
    for (let xx = 0; xx < size; xx++) {
      const n = rnd(y * size + xx) * 0.55 + fibre * 0.45;
      const v = 200 + n * 55;
      const i = (y * size + xx) * 4;
      img.data[i] = img.data[i + 1] = img.data[i + 2] = v; img.data[i + 3] = 255;
    }
  }
  x.putImageData(img, 0, 0);
  const t = new THREE.CanvasTexture(c);
  t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.repeat.set(6, 3);
  t.anisotropy = 8;
  return t;
}

export function makeDesk({ width = 380, depth = 150, thick = 4.5 } = {}) {
  const tex = grain();
  const top = new THREE.MeshPhysicalMaterial({ color: 0xe0ded8, roughness: 0.82, roughnessMap: tex, metalness: 0, sheen: 0, clearcoat: 0, clearcoatRoughness: 0.5 });
  const mesh = new THREE.Mesh(slab(width, depth, thick, 6, 1.6, undefined, 6), top);
  mesh.rotation.x = -Math.PI / 2;
  mesh.position.y = -thick / 2;
  mesh.receiveShadow = true;
  const group = new THREE.Group();
  group.add(mesh);
  return {
    group, mesh, width, depth,
    setTheme(theme) {
      const dark = theme === 'dark';
      top.color.set(dark ? 0x323238 : 0xe2e0da);
      top.roughness = dark ? 0.62 : 0.86;
      top.clearcoat = 0;
      top.envMapIntensity = dark ? 0.08 : 0.45;
      top.clearcoatRoughness = dark ? 0.32 : 0.5;
      top.needsUpdate = true;
    },
  };
}
