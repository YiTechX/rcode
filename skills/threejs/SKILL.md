---
name: threejs
description: Building 3D scenes, product viewers and small games for the browser with Three.js. Use it when the user asks for something in 3D, a scene, a game world or WebGL.
---

# 3D in the browser with Three.js

## Set up
- In a project with a bundler: `npm install three`. For a single page, use an import map with a fixed version. Never mix versions, and never load the old `three.min.js`.
- Module files, textures and models do not load from `file://`. Keep a small scene in one HTML file, or start `python3 -m http.server 8123` in the background and open `http://localhost:8123`.

This start works; keep its order:

```html
<!doctype html>
<meta charset="utf-8"><meta name="viewport" content="width=device-width">
<style>html, body { margin: 0; height: 100%; overflow: hidden } canvas { display: block }</style>
<script type="importmap">{"imports": {
  "three": "https://cdn.jsdelivr.net/npm/three@0.188.0/build/three.module.js",
  "three/addons/": "https://cdn.jsdelivr.net/npm/three@0.188.0/examples/jsm/"}}</script>
<script type="module">
import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';

const renderer = new THREE.WebGLRenderer({ antialias: true });
renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
renderer.toneMapping = THREE.ACESFilmicToneMapping;
renderer.shadowMap.enabled = true;
document.body.append(renderer.domElement);

const scene = new THREE.Scene();
// Light from all around, so that no side is black and metal has something to reflect.
scene.environment = new THREE.PMREMGenerator(renderer).fromScene(new RoomEnvironment(), 0.04).texture;
scene.environmentIntensity = 0.4;
const sun = new THREE.DirectionalLight('#ffe2b8', 3);
sun.position.set(6, 10, 4);
sun.castShadow = true;
sun.shadow.mapSize.set(2048, 2048);
Object.assign(sun.shadow.camera, { left: -12, right: 12, top: 12, bottom: -12 });
sun.shadow.normalBias = 0.03;
scene.add(sun);

const camera = new THREE.PerspectiveCamera(40, 1, 0.1, 200);
camera.position.set(7, 5, 9);
const controls = new OrbitControls(camera, renderer.domElement);
controls.enableDamping = true;

function resize() {
  renderer.setSize(innerWidth, innerHeight);
  camera.aspect = innerWidth / innerHeight;
  camera.updateProjectionMatrix();
}
addEventListener('resize', resize);
resize();

const timer = new THREE.Timer();
timer.connect(document);
renderer.setAnimationLoop(now => {
  timer.update(now);
  const dt = Math.min(timer.getDelta(), 0.05); // After a pause nothing jumps.
  controls.update();
  renderer.render(scene, camera);
});
window.app = { THREE, scene, camera, renderer }; // For checks with browser_eval.
</script>
```

## Make it look like something
- Decide on a place, a time of day and three to five colours first. Background, fog and light share them.
- One warm main light with shadows, soft light from the environment, sometimes a cool light from behind. Not five lamps.
- `MeshStandardMaterial` with different `roughness` values. Real edges are never sharp: `RoundedBoxGeometry`, bevels, more segments on round shapes.
- Build things from several parts with small differences in size, angle and colour. A tree is a tapered trunk and overlapping, shifted crowns, not a cone on a cylinder.
- Things stand on the ground, with sizes that fit each other. One unit is one metre.
- Frame it like a photo: a field of view of 30 to 45, something in front, the subject off centre, a horizon.

## Movement and games
- Multiply every speed with `dt`. Smooth following: `x += (target - x) * (1 - Math.exp(-8 * dt))`.
- Keys by `event.code` in a set, cleared on `blur`. Add touch controls if it may be opened on a phone.
- Collisions: simple boxes and spheres are enough for most games. For stacks and slopes take a physics library such as `@dimforge/rapier3d-compat`.
- A game needs a start, a goal, a way to lose, a restart without reloading, and a sign for what just happened.

## Keep it fast
- Same shape many times: one `InstancedMesh`. Share geometries and materials.
- Create nothing in the loop; reuse vectors.
- One light with shadows and a tight shadow camera. `dispose()` what you remove.
- Check `app.renderer.info.render`: below 200 calls and a million triangles is fine on a phone too.

## Check it
1. Open the page. A black picture is usually an error in the console, a camera inside an object, or missing light.
2. Take a screenshot, change the view with `app.camera.position.set(...)`, and take another one from the side and from close up. Floating, overlapping and tiny things only show up there.
3. Use it like a visitor: `browser_click` with `x` and `y` from the screenshot, `browser_key` with `times` in a game. Then look at the state with `browser_eval`.
4. The browser here may draw without a graphics card, so a low frame rate in it says little. Count draw calls instead.
