// A little companion at the foot of the side bar. It hops while a task is running.
import { $, h } from './dom.js';
import { L } from './i18n.js';
import { S } from './state.js';

// A face is two short strokes and nothing else. Straight ones blink.
const bar = (x, y, turn = 0) => `<path class="b" style="transform-origin:${x}px ${y + 4}px" d="M${x} ${y}l${turn} 8"/>`;
const up = (x, y) => `<path d="M${x - 4.5} ${y + 3}q4.5-6 9 0"/>`, down = (x, y) => `<path d="M${x - 4.5} ${y}q4.5 6 9 0"/>`;

// Name, colour, shape and face, in a square of 100.
export const PETS = {
  mirmir: ['Mırmır', '#8250ff', 'M22 16C28 14 37 26 43 28C50 27 55 27 60 28C66 24 74 12 79 15C85 19 82 38 83 45C92 56 92 74 80 82C68 91 34 92 21 82C9 73 9 56 19 46C19 36 16 18 22 16Z', up(38, 56) + up(60, 56)],
  jole: [L('Jöle', 'Jelly'), '#12b981', 'M50 14C72 14 80 34 82 54C83 66 93 72 88 82C83 90 74 79 66 82C58 86 58 94 48 92C40 90 42 80 32 80C22 80 14 90 10 80C7 72 17 66 18 54C20 32 28 14 50 14Z', bar(42, 42, -1) + bar(58, 42, 1)],
  hayalet: [L('Puf', 'Boo'), '#8d96ad', 'M58 11C78 14 86 32 82 52C78 74 66 90 46 90C34 90 36 80 24 80C16 80 8 84 9 78C11 72 20 68 20 56C18 28 34 8 58 11Z', down(48, 40) + down(68, 42)],
  kaktus: [L('Diken', 'Spike'), '#e0326f', 'M46 10C51 9 54 24 60 27C66 29 80 17 84 22C88 28 75 40 77 47C79 54 94 58 92 65C90 72 74 67 68 73C62 79 66 93 58 93C51 93 48 80 40 78C32 77 19 87 15 81C11 75 24 64 23 56C22 48 7 40 11 34C16 28 29 37 35 32C41 27 40 11 46 10Z', bar(43, 46) + '<path d="M62 46l-7 5 7 4"/>'],
  filiz: [L('Filiz', 'Sprout'), '#e8820c', 'M54 8C62 9 58 20 54 28C76 30 92 46 90 66C88 84 70 90 50 90C26 90 9 82 10 64C11 44 28 30 46 29C44 20 46 8 54 8Z', bar(36, 54) + up(60, 56)],
  ay: [L('Ay', 'Moon'), '#c99a06', 'M62 10C72 9 72 18 64 22C50 30 46 48 56 60C64 70 76 68 84 64C92 60 96 68 90 76C80 90 62 94 46 90C22 84 8 66 11 46C14 24 38 11 62 10Z', down(29, 46) + down(43, 63)],
  balon: [L('Damla', 'Drop'), '#e5484d', 'M68 9C76 8 72 20 78 32C90 50 86 74 68 85C50 95 24 91 15 74C6 56 14 38 32 30C48 23 56 11 68 9Z', bar(40, 53, 2) + bar(56, 51, 2)],
  kup: [L('Küp', 'Cube'), '#1479e6', 'M24 20C34 14 70 12 80 19C90 27 89 66 82 78C74 89 34 92 21 83C10 74 9 32 24 20Z', bar(40, 46) + bar(58, 46)],
};

export function picture(name) {
  const [, colour, shape, face] = PETS[name];
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><style>.b{animation:b 4.6s infinite}@keyframes b{0%,93%,100%{transform:scaleY(1)}96%{transform:scaleY(.1)}}@media(prefers-reduced-motion:reduce){.b{animation:none}}</style><defs><clipPath id="c"><path d="${shape}"/></clipPath><filter id="s" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="3"/></filter></defs><path d="${shape}" fill="${colour}"/><path d="${shape}" clip-path="url(#c)" fill="none" stroke="#fff" stroke-width="8" opacity=".55" filter="url(#s)"/><g fill="none" stroke="#fff" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round">${face}</g></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

export function drawPet() {
  const side = $('#side');
  $('#pet', side)?.remove();
  const name = S.cfg.pet;
  if (!PETS[name]) return;
  const img = h('img', { src: picture(name), alt: '', width: 80, height: 80 });
  side.insertBefore(h('button#pet', {
    title: PETS[name][0], 'aria-label': PETS[name][0],
    onclick: () => img.animate([{ transform: 'scale(1)' }, { transform: 'scale(1.25, .7)' }, { transform: 'scale(.85, 1.2)' }, { transform: 'scale(1)' }], 450),
  }, img), $('.foot', side));
}
