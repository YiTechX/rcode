---
name: threejs-video
description: "Rendering a Three.js scene to a video file: product shots, logo animations, title sequences, trailers of a 3D game, looping backgrounds. Use it when the user wants a 3D animation as MP4, WebM or GIF."
---

# A video made with Three.js

Every frame is drawn on its own and handed to ffmpeg. The result is perfectly smooth however slow the computer is. Never film the screen.

Needed: `node -v` (18 or newer), `ffmpeg -version`, and Chrome or Edge. If ffmpeg is missing, give the user the command (`winget install Gyan.FFmpeg`, `brew install ffmpeg`, `sudo apt install ffmpeg`) and wait. Load the `threejs` skill too for the scene itself: light, materials, camera.

## 1. Plan the shots
Settle length, shape and frame rate before you write code. Without a wish: 8 s, 1920×1080, 60 frames per second; for phones 1080×1920. Write a short list: from second to second, what is seen, how the camera moves. The best picture comes first. Two to four shots are enough for 10 s.

## 2. The scene is a function of time
`scene.html` draws exactly the moment it is asked for:

```js
const { width, height } = Object.fromEntries(new URLSearchParams(location.search));
const renderer = new THREE.WebGLRenderer({ antialias: true, preserveDrawingBuffer: true });
renderer.setPixelRatio(1);
renderer.setSize(+width || 1280, +height || 720);
window.DURATION = 8;
window.renderAt = t => { place(t); renderer.render(scene, camera); };
window.ready = loadEverything();   // promise: textures, models, document.fonts.ready
// For looking at it in the preview; the recorder adds ?record.
if (!location.search.includes('record')) ready.then(() => renderer.setAnimationLoop(ms => renderAt(ms / 1000 % DURATION)));
```

- `place(t)` works out every position from `t` alone. No `Clock`, no `+= speed`, no `Date.now()`, no `Math.random()` while drawing; take random numbers from a generator with a fixed seed when building the scene. `mixer.setTime(t)` for animations of a model.
- Physics or particles with a memory: work out all steps beforehand and store them, or step from 0 in fixed steps.
- Move with easing. `const s = (a, b) => THREE.MathUtils.smootherstep(t, a, b)` gives 0 to 1 between two seconds; use it for camera and objects. Nothing starts or stops abruptly.
- A loop closes when everything turns through whole circles: `t / DURATION * Math.PI * 2`.
- Text: draw it on a canvas and use that as a texture, or place HTML above it. HTML is not part of the WebGL picture; then set `SHOT = 'page'` below.
- With `EffectComposer` call `composer.render()` and add `OutputPass` last, otherwise the colours are too dark.

## 3. Record
`npm i -D playwright-core` (small, uses the browser that is installed), then `record.mjs`:

```js
import { chromium } from 'playwright-core';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import http from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, join, normalize } from 'node:path';

const [out = 'video.mp4', width = 1920, height = 1080, fps = 60] = process.argv.slice(2);
const SHOT = 'canvas', KIND = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.svg': 'image/svg+xml', '.wasm': 'application/wasm' };
const site = http.createServer(async (q, r) => {
  try {
    const path = normalize(decodeURIComponent(q.url.split('?')[0]));
    const file = await readFile(join(process.cwd(), path));
    r.setHeader('content-type', KIND[extname(path)] || 'application/octet-stream').end(file);
  } catch { r.writeHead(404).end(); }
}).listen(0, '127.0.0.1');
await once(site, 'listening');

const args = ['--use-angle=default', '--ignore-gpu-blocklist', '--enable-unsafe-swiftshader'];
let browser;
for (const how of [{ channel: 'chrome' }, { channel: 'msedge' }, { executablePath: process.env.CHROME }])
  browser ??= await chromium.launch({ ...how, args }).catch(() => undefined);
if (!browser) throw new Error('No Chrome or Edge found. Set CHROME to its path.');
const page = await browser.newPage({ viewport: { width: +width, height: +height } });
page.on('pageerror', e => { console.error(e); process.exit(1); });
page.on('console', m => m.type() === 'error' && console.error(m.text()));
await page.goto(`http://127.0.0.1:${site.address().port}/scene.html?record&width=${width}&height=${height}`);
await page.evaluate(() => window.ready);

const frames = Math.round(await page.evaluate(() => window.DURATION) * fps);
const ff = spawn('ffmpeg', ['-y', '-v', 'error', '-f', 'image2pipe', '-framerate', String(fps), '-i', '-', '-c:v', 'libx264', '-crf', '17', '-preset', 'medium', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', out], { stdio: ['pipe', 'inherit', 'inherit'] });
const closed = once(ff, 'close');
for (let i = 0; i < frames; i++) {
  let picture;
  if (SHOT === 'page') { await page.evaluate(t => window.renderAt(t), i / fps); picture = await page.screenshot({ type: 'jpeg', quality: 97 }); }
  else picture = Buffer.from(await page.evaluate(t => { window.renderAt(t); return document.querySelector('canvas').toDataURL('image/jpeg', 0.97).split(',')[1]; }, i / fps), 'base64');
  if (!ff.stdin.write(picture)) await once(ff.stdin, 'drain');
  if (i % fps === 0) console.log(`${i}/${frames}`);
}
ff.stdin.end();
const [code] = await closed;
await browser.close();
site.close();
process.exit(code);
```

First a small draft, `node record.mjs draft.mp4 640 360 15`, and look at it. Then the full one as a background command; 8 s at full size take from one to several minutes, much longer without a graphics card.

## 4. Look, then improve
`ffmpeg -y -v error -i draft.mp4 -vf "fps=2,scale=320:-1,tile=4x4" -frames:v 1 sheet.png`, then read `sheet.png`: is the subject large and in the picture, is anything black or cut off, does every shot differ from the last? Fix it in the draft, not in the full version.

Sound: `ffmpeg -i video.mp4 -i music.mp3 -c:v copy -c:a aac -shortest out.mp4`, only with music the user may use. For a GIF or a size limit see the `video` skill.

Hand over the MP4 as a link on its own line, and keep `scene.html` and `record.mjs`, so that changes are quick. Say that you checked still pictures, not the motion.
