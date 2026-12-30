// A little companion at the foot of the side bar. It hops while a task is running.
import { $, h } from './dom.js';
import { L } from './i18n.js';
import { S } from './state.js';

const eye = (x, y) => `<path d="M${x} ${y}v8"/>`, smile = (x, y) => `<path d="M${x - 5} ${y}q5 6 10 0"/>`, arc = (x, y) => `<path d="M${x - 5} ${y + 3}q5-7 10 0"/>`;
// Shape, colour and face of each, in a square of 100.
export const PETS = {
  mirmir: ['Mırmır', '#8b5cf6', 'M20 46 18 14 40 28Q50 25 60 28L82 14 80 46Q92 62 82 78 68 90 50 90T18 78Q8 62 20 46Z', arc(38, 54) + arc(62, 54) + smile(50, 68)],
  jole: [L('Jöle', 'Jelly'), '#22c58b', 'M14 82Q14 22 50 22T86 82Q86 92 74 87 62 82 50 89 38 82 26 87 14 92 14 82Z', eye(40, 48) + eye(60, 48)],
  hayalet: [L('Puf', 'Boo'), '#aeb6c8', 'M22 88V46C22 24 34 12 50 12S78 24 78 46V88L68 78 59 88 50 78 41 88 32 78Z', eye(40, 40) + eye(60, 40) + '<path d="M47 60q3 5 6 0"/>'],
  kaktus: [L('Diken', 'Spike'), '#4d9f38', 'M36 90V62H26Q14 62 14 48V40Q20 32 27 40V49H36V26Q50 2 64 26V57H73V36Q80 28 86 36V55Q86 70 72 70H64V90Z', arc(43, 34) + arc(57, 34)],
  filiz: [L('Filiz', 'Sprout'), '#e0922f', 'M50 32Q48 18 30 14 34 32 49 32 52 14 72 8 74 28 53 33 90 38 88 66 84 90 50 90T12 66Q10 38 50 32Z', eye(39, 56) + smile(62, 60)],
  ay: [L('Ay', 'Moon'), '#e9c13c', 'M62 10C40 18 34 44 44 60S70 80 90 66C84 84 66 94 46 90 24 86 10 68 12 48S34 10 62 10Z', arc(27, 46) + smile(35, 64)],
  balon: [L('Balon', 'Balloon'), '#ef5a6f', 'M50 8C72 8 84 24 84 42S66 76 54 78L60 88H40L46 78C34 76 16 60 16 42S28 8 50 8Z', eye(39, 34) + eye(61, 34) + smile(50, 54)],
  kup: [L('Küp', 'Cube'), '#2f86e8', 'M30 16H72Q86 16 86 30V72Q86 86 72 86H30Q14 86 14 72V30Q14 16 30 16Z', eye(38, 42) + '<path d="M58 45l10 3"/>' + smile(50, 62)],
};

export function picture(name) {
  const [, colour, shape, face] = PETS[name];
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><radialGradient id="g" cx=".4" cy=".3" r=".8"><stop offset="0" stop-color="#fff" stop-opacity=".35"/><stop offset=".7" stop-color="#fff" stop-opacity="0"/></radialGradient></defs><path d="${shape}" fill="${colour}"/><path d="${shape}" fill="url(#g)" stroke="#fff" stroke-opacity=".45" stroke-width="2.5" stroke-linejoin="round"/><g fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round">${face}</g></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

export function drawPet() {
  const side = $('#side');
  $('#pet', side)?.remove();
  const name = S.cfg.pet;
  if (!PETS[name]) return;
  const img = h('img', { src: picture(name), alt: '', width: 72, height: 72 });
  side.insertBefore(h('button#pet', {
    title: PETS[name][0], 'aria-label': PETS[name][0],
    onclick: () => img.animate([{ transform: 'scale(1)' }, { transform: 'scale(1.25, .7)' }, { transform: 'scale(.85, 1.2)' }, { transform: 'scale(1)' }], 450),
  }, img), $('.foot', side));
}
