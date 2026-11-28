// A studio built in code and baked into an environment map: a soft room with three softboxes.
// It is what glass, aluminium and the glossy desk reflect, so highlights travel across them as the
// camera moves. No image files: every surface here is a flat emissive panel.
import * as THREE from 'three';

function room(theme) {
  const dark = theme === 'dark';
  const scene = new THREE.Scene();
  const box = new THREE.Mesh(new THREE.BoxGeometry(60, 30, 60), new THREE.MeshBasicMaterial({ side: THREE.BackSide, color: dark ? 0x060607 : 0xb9b6ae }));
  box.position.y = 10;
  scene.add(box);
  const floor = new THREE.Mesh(new THREE.PlaneGeometry(60, 60), new THREE.MeshBasicMaterial({ color: dark ? 0x040405 : 0x8f8b83 }));
  floor.rotation.x = -Math.PI / 2; floor.position.y = -4.9;
  scene.add(floor);
  const panel = (w, h, x, y, z, k, rx = 0, ry = 0) => {
    const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: new THREE.Color(k, k, k * 0.98), side: THREE.DoubleSide }));
    m.position.set(x, y, z); m.rotation.set(rx, ry, 0); m.lookAt(0, 0, 0);
    scene.add(m);
  };
  if (dark) {
    // Night: no daylight, only the faint glow of a far window and a ceiling strip, so edges still catch light.
    panel(26, 1.2, 0, 19, -6, 0.45);
    panel(2, 10, -26, 6, 8, 0.7);
    panel(10, 6, 20, 6, -24, 0.12);
  } else {
    panel(30, 14, 0, 19, 4, 7.5);           // the big overhead softbox
    panel(3, 18, -27, 8, 6, 5.5);           // a tall strip on the left: the moving highlight on glass
    panel(14, 10, 22, 8, -20, 3.2);         // a window behind on the right
    panel(40, 6, 0, 2, 29, 1.6);            // bounce from the front
  }
  return scene;
}

export function makeEnvironment(renderer, theme) {
  const pmrem = new THREE.PMREMGenerator(renderer);
  const rt = pmrem.fromScene(room(theme), 0.02);
  pmrem.dispose();
  return rt.texture;
}
