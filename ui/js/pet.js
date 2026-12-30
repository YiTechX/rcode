// A little companion at the foot of the side bar. It hops while a task is running.
import { $, h } from './dom.js';
import { L } from './i18n.js';
import { S } from './state.js';

// Faces: an open eye with two glints, a closed happy one, mouths and cheeks.
const eye = (x, y) => `<g class="b" style="transform-origin:${x}px ${y}px"><ellipse cx="${x}" cy="${y}" rx="4.6" ry="6.4" fill="#fff"/><ellipse cx="${x + .6}" cy="${y + 1}" rx="2.7" ry="4" fill="#1d1530"/><circle cx="${x + 1.6}" cy="${y - 1}" r="1.3" fill="#fff"/><circle cx="${x - .6}" cy="${y + 2.8}" r=".6" fill="#fff"/></g>`;
const line = (d, w = 3.6, c = '#fff') => `<path d="${d}" fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"/>`;
const happy = (x, y) => line(`M${x - 5.5} ${y + 3}q5.500-8 11 0`, 4);
const smile = (x, y, w = 6) => line(`M${x - w} ${y}q${w} ${w} ${2 * w} 0`, 3);
const open = (x, y) => `<path d="M${x - 6} ${y}q6 1 12 0-1 8-6 8t-6-8Z" fill="#3a1030"/><path d="M${x - 3.500} ${y + 5.500}q3.500-3 7 0-1.500 2.500-3.500 2.500t-3.500-2.500Z" fill="#ff7b9c"/>`;
const cheeks = (x1, x2, y) => [x1, x2].map(x => `<ellipse cx="${x}" cy="${y}" rx="5.500" ry="3.200" fill="#ff5d8f" opacity=".55"/>`).join('');
const spark = (x, y, r, c = '#fff') => `<path class="t" style="transform-origin:${x}px ${y}px" d="M${x} ${y - r}Q${x} ${y} ${x + r} ${y}Q${x} ${y} ${x} ${y + r}Q${x} ${y} ${x - r} ${y}Q${x} ${y} ${x} ${y - r}Z" fill="${c}"/>`;

// Name, the light, main and dark colour, shape, what lies behind it and what lies on it.
export const PETS = {
  mirmir: ['Mırmır', ['#c9a8ff', '#8b5cf6', '#4c1d95'], 'M21 46Q14 22 18 14Q30 16 40 28Q50 25 60 28Q70 16 82 14Q86 22 79 46Q92 62 83 78Q70 91 50 91T17 78Q8 62 21 46Z',
    line('M80 76q18 2 13-16', 8, '#7c3aed'),
    `<path d="M23 22l11 9-9 6ZM77 22l-11 9 9 6Z" fill="#ff9ec4"/>${eye(37, 54)}${eye(63, 54)}${cheeks(27, 73, 66)}<path d="M47 63h6l-3 3.500Z" fill="#ff9ec4"/>${line('M50 66q-1 6-7 4M50 66q1 6 7 4', 2.400)}${line('M24 61l-13-3M24 68l-13 3M76 61l13-3M76 68l13 3', 1.400)}${line('M38 88v-6M62 88v-6', 2.400, '#4c1d95')}`],
  jole: [L('Jöle', 'Jelly'), ['#a7f3d0', '#22c58b', '#056349'], 'M13 82Q13 20 50 20T87 82Q87 93 75 88Q63 82 56 87Q50 92 44 87Q37 82 25 88Q13 93 13 82Z',
    '<circle cx="12" cy="40" r="4" fill="#6ee7b7"/><circle cx="90" cy="54" r="2.800" fill="#6ee7b7"/>',
    `<circle cx="32" cy="70" r="3.500" fill="#fff" opacity=".3"/><circle cx="70" cy="40" r="2.500" fill="#fff" opacity=".35"/><circle cx="66" cy="74" r="5" fill="#fff" opacity=".18"/>${eye(38, 50)}${eye(62, 50)}${cheeks(27, 73, 61)}${open(50, 61)}${line('M50 20q-2-10 8-12', 3, '#22c58b')}<circle cx="59" cy="8" r="4.500" fill="#a7f3d0"/>`],
  hayalet: [L('Puf', 'Boo'), ['#ffffff', '#c3cbe0', '#6f7896'], 'M20 86V46C20 23 33 11 50 11S80 23 80 46V86Q80 92 74 87L68 81L61 88Q59 90 57 88L50 81L43 88Q41 90 39 88L32 81L26 87Q20 92 20 86Z',
    `${spark(12, 28, 6)}${spark(90, 62, 4)}`,
    `${line('M21 56q-12 2-10 12M79 56q12-4 12-14', 6, '#dbe1f0')}${eye(39, 42)}${eye(61, 42)}${cheeks(29, 71, 53)}<ellipse cx="50" cy="56" rx="4" ry="5" fill="#2b2340"/><path d="M50 70l-11-6v12ZM50 70l11-6v12Z" fill="#ef4464"/><circle cx="50" cy="70" r="3.200" fill="#b91c45"/>`],
  kaktus: [L('Diken', 'Spike'), ['#b7ee8a', '#4d9f38', '#1f5220'], 'M36 76V64H26Q13 64 13 50V42Q13 35 20 35T27 42V50H36V28Q36 13 50 13T64 28V58H73V38Q73 31 80 31T87 38V55Q87 72 72 72H64V76Z',
    '', `${line('M43 24v-5M57 30v-5M20 44v-4M80 41v-4M44 68v-4M58 66v-4', 1.800, '#eaffd8')}${eye(43, 36)}${eye(57, 36)}${cheeks(39, 61, 46)}${open(50, 47)}<g fill="#ff6fa5"><circle cx="50" cy="7" r="4.500"/><circle cx="43.500" cy="11" r="4.500"/><circle cx="56.500" cy="11" r="4.500"/></g><circle cx="50" cy="12" r="3.200" fill="#ffd84d"/><path d="M27 74h46l-6 21H33Z" fill="#d9663d"/><rect x="24" y="71" width="52" height="8" rx="3" fill="#ef8354"/>${line('M38 85q12 4 24 0', 2, '#a8401f')}`],
  filiz: [L('Filiz', 'Sprout'), ['#ffd59a', '#e8912f', '#8a4410'], 'M50 33Q66 34 78 43Q90 55 89 68Q84 91 50 91T11 68Q10 55 22 43Q34 34 50 33Z',
    '<path d="M50 35Q47 17 27 15Q31 35 50 35Z" fill="#58c552"/><path d="M50 35Q53 10 77 7Q77 31 50 35Z" fill="#7ede63"/>',
    `${line('M50 35q-3-10-13-14M50 35q4-13 17-20', 1.600, '#2f8a34')}${eye(37, 59)}${happy(63, 59)}${cheeks(26, 74, 70)}${open(50, 68)}<g fill="#8a4410" opacity=".45"><circle cx="31" cy="47" r="1.600"/><circle cx="70" cy="48" r="2"/><circle cx="66" cy="80" r="1.500"/></g>`],
  ay: [L('Ay', 'Moon'), ['#fff3b0', '#f2c53d', '#9a6a0a'], 'M62 12C42 20 34 44 44 60S70 80 91 67C85 85 67 95 47 91C25 87 9 69 11 47S34 10 62 12Z',
    `${spark(80, 24, 9, '#ffe680')}${spark(68, 46, 5, '#ffe680')}${spark(92, 46, 3.500, '#fff')}`,
    `${happy(25, 48)}${happy(42, 67)}${cheeks(20, 48, 74)}${smile(30, 63, 5)}<circle cx="24" cy="30" r="3.500" fill="#c4900f" opacity=".5"/><circle cx="62" cy="84" r="4.500" fill="#c4900f" opacity=".45"/><path d="M27 19Q36-2 62 12Q46 14 38 24Z" fill="#5468d4"/>${line('M27 20q6 2 12 3', 5, '#e8ecff')}<circle cx="63" cy="13" r="5" fill="#fff"/>`],
  balon: [L('Balon', 'Balloon'), ['#ffb3bd', '#ef4a66', '#8f1630'], 'M50 7C72 7 85 24 85 43S66 76 53 79H47C34 76 15 62 15 43S28 7 50 7Z',
    line('M50 85q-9 5 0 8t-2 7', 1.800, '#c9c9d4'),
    `<path d="M47 78h6l5 8H42Z" fill="#c9284a"/><ellipse cx="33" cy="25" rx="6" ry="10" transform="rotate(35 33 25)" fill="#fff" opacity=".55"/>${eye(39, 42)}${eye(61, 42)}${cheeks(28, 72, 54)}${open(50, 55)}${line('M33 30q5-4 10-1M57 29q5-3 10 1', 2.400)}`],
  kup: [L('Küp', 'Cube'), ['#a5d4ff', '#2f86e8', '#123f8a'], 'M30 20H72Q86 20 86 34V74Q86 88 72 88H30Q14 88 14 74V34Q14 20 30 20Z',
    `${line('M50 20v-10', 3, '#8fb8e8')}<circle class="t" style="transform-origin:50px 8px" cx="50" cy="8" r="5.500" fill="#5ef0ff"/><rect x="5" y="44" width="12" height="20" rx="5" fill="#1d5fb8"/><rect x="83" y="44" width="12" height="20" rx="5" fill="#1d5fb8"/>`,
    `<rect x="23" y="33" width="54" height="40" rx="12" fill="#0b1a36"/><g>${line('M34 50q5-8 11 0', 4, '#5ef0ff')}${line('M55 46l10 4-10 4', 4, '#5ef0ff')}${line('M43 63q7 6 14 0', 3, '#5ef0ff')}</g>${line('M28 38q8-3 16-2', 2, '#6c86b8')}<g fill="#dcebff"><circle cx="24" cy="81" r="2"/><circle cx="76" cy="81" r="2"/></g>`],
};

export function picture(name) {
  const [, [light, main, dark], shape, behind, face] = PETS[name];
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="-4 -4 108 108"><style>.b{animation:b 4.6s infinite}.t{animation:t 2.4s ease-in-out infinite}@keyframes b{0%,93%,100%{transform:scaleY(1)}96%{transform:scaleY(.08)}}@keyframes t{50%{transform:scale(.55);opacity:.6}}@media(prefers-reduced-motion:reduce){*{animation:none!important}}</style>
<defs><radialGradient id="g" cx=".38" cy=".28" r=".85"><stop offset="0" stop-color="${light}"/><stop offset=".5" stop-color="${main}"/><stop offset="1" stop-color="${dark}"/></radialGradient><clipPath id="c"><path d="${shape}"/></clipPath><filter id="s" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="2.6"/></filter></defs>
${behind}<path d="${shape}" fill="${main}" opacity=".55" filter="url(#s)"/><path d="${shape}" fill="url(#g)"/>
<g clip-path="url(#c)"><path d="${shape}" fill="none" stroke="#fff" stroke-width="7" opacity=".6" filter="url(#s)"/><ellipse cx="36" cy="33" rx="15" ry="9" transform="rotate(-30 36 33)" fill="#fff" opacity=".28" filter="url(#s)"/></g>${face}</svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

export function drawPet() {
  const side = $('#side');
  $('#pet', side)?.remove();
  const name = S.cfg.pet;
  if (!PETS[name]) return;
  const img = h('img', { src: picture(name), alt: '', width: 104, height: 104 });
  side.insertBefore(h('button#pet', {
    title: PETS[name][0], 'aria-label': PETS[name][0],
    onclick: () => img.animate([{ transform: 'scale(1)' }, { transform: 'scale(1.25, .7)' }, { transform: 'scale(.85, 1.2)' }, { transform: 'scale(1)' }], 450),
  }, img), $('.foot', side));
}
