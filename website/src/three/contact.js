// Soft contact shadows: the scene is rendered from under the desk into a small depth-darkness texture,
// blurred twice, and laid on the desk. It gives the soft, grounded shadow (and the occlusion where an
// object meets the desk) that a shadow map alone cannot. Re-rendered only when something moved.
import * as THREE from 'three';
import { HorizontalBlurShader } from 'three/addons/shaders/HorizontalBlurShader.js';
import { VerticalBlurShader } from 'three/addons/shaders/VerticalBlurShader.js';

export function contactShadows(renderer, { width = 360, depth = 170, height = 60, res = 512, blur = 2.4, darkness = 1.4, opacity = 0.62 } = {}) {
  const group = new THREE.Group();
  const rt = new THREE.WebGLRenderTarget(res, Math.round(res * depth / width));
  rt.texture.generateMipmaps = false;
  const rtBlur = rt.clone();
  const plane = new THREE.Mesh(new THREE.PlaneGeometry(width, depth).rotateX(Math.PI / 2),
    new THREE.MeshBasicMaterial({ map: rt.texture, transparent: true, opacity, depthWrite: false, toneMapped: false }));
  plane.renderOrder = 1;
  plane.scale.y = -1;
  plane.position.y = 0.06;
  group.add(plane);
  const blurPlane = new THREE.Mesh(plane.geometry);
  const cam = new THREE.OrthographicCamera(-width / 2, width / 2, depth / 2, -depth / 2, 0, height);
  cam.rotation.x = Math.PI / 2;
  group.add(cam);

  const depthMat = new THREE.MeshDepthMaterial();
  depthMat.userData.darkness = { value: darkness };
  depthMat.onBeforeCompile = (shader) => {
    shader.uniforms.darkness = depthMat.userData.darkness;
    shader.fragmentShader = /* glsl */`uniform float darkness;\n${shader.fragmentShader.replace(
      'gl_FragColor = vec4( vec3( 1.0 - fragCoordZ ), opacity );',
      'gl_FragColor = vec4( vec3( 0.0 ), ( 1.0 - fragCoordZ ) * darkness );')}`;
  };
  depthMat.depthTest = false; depthMat.depthWrite = false;
  const hBlur = new THREE.ShaderMaterial(HorizontalBlurShader); hBlur.depthTest = false;
  const vBlur = new THREE.ShaderMaterial(VerticalBlurShader); vBlur.depthTest = false;

  function blurPass(amount) {
    blurPlane.visible = true;
    blurPlane.material = hBlur;
    hBlur.uniforms.tDiffuse.value = rt.texture; hBlur.uniforms.h.value = amount / 256;
    renderer.setRenderTarget(rtBlur); renderer.render(blurPlane, cam);
    blurPlane.material = vBlur;
    vBlur.uniforms.tDiffuse.value = rtBlur.texture; vBlur.uniforms.v.value = amount / 256;
    renderer.setRenderTarget(rt); renderer.render(blurPlane, cam);
    blurPlane.visible = false;
  }

  return {
    group,
    setOpacity(o) { plane.material.opacity = o; },
    // Render the casters (and nothing else) from below.
    update(scene, casters) {
      const prevTarget = renderer.getRenderTarget();
      const prevBg = scene.background, prevOverride = scene.overrideMaterial;
      const hidden = [];
      scene.traverse((o) => { if (o.isMesh || o.isLine || o.isPoints) { if (!casters.has(o) && o.visible) { o.visible = false; hidden.push(o); } } });
      plane.visible = false;
      scene.background = null;
      scene.overrideMaterial = depthMat;
      const prevClear = renderer.getClearAlpha();
      renderer.setClearAlpha(0);
      renderer.setRenderTarget(rt);
      renderer.clear();
      renderer.render(scene, cam);
      scene.overrideMaterial = prevOverride;
      blurPass(blur);
      blurPass(blur * 0.4);
      renderer.setRenderTarget(prevTarget);
      renderer.setClearAlpha(prevClear);
      for (const o of hidden) o.visible = true;
      plane.visible = true;
      scene.background = prevBg;
    },
    dispose() { rt.dispose(); rtBlur.dispose(); },
  };
}
