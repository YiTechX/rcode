// Interface language. Every text stands next to its translation where it is used:
// L('Yeni görev', 'New task'). main.js sets the language before any other module loads.

let turkish = false;

export function setLanguage(code) {
  turkish = code === 'tr';
  document.documentElement.lang = code;
}

export const L = (tr, en) => (turkish ? tr : en);

/** By hand, because the first use of the browser's own number formats takes longer than a frame. */
const fixed = (n, digits) => (turkish ? n.toFixed(digits).replace('.', ',') : n.toFixed(digits));

const MONTHS = () => L('Oca Şub Mar Nis May Haz Tem Ağu Eyl Eki Kas Ara', 'Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec').split(' ');

/** "20 Ara" or "Dec 20" */
export function date(at) {
  const d = new Date(at), month = MONTHS()[d.getMonth()];
  return L(`${d.getDate()} ${month}`, `${month} ${d.getDate()}`);
}

/** 1240 → "1,2 B" or "1.2k" */
export function short(n) {
  if (n < 1000) return String(n);
  if (n < 1e6) return fixed(n / 1000, n < 1e4 ? 1 : 0) + L(' B', 'k');
  return fixed(n / 1e6, 1) + L(' Mn', 'M');
}

/** Duration of a step; empty if it is too short to matter. */
export function duration(ms) {
  if (ms < 950) return '';
  if (ms < 60_000) return fixed(ms / 1000, ms < 10_000 && ms % 1000 ? 1 : 0) + L(' sn', 's');
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)}${L(' dk', 'm')} ${s % 60}${L(' sn', 's')}`;
}

/** Time since a moment, for the list of tasks. */
export function ago(at) {
  const m = Math.floor((Date.now() - at) / 60_000);
  if (m < 1) return L('şimdi', 'now');
  if (m < 60) return m + L(' dk', 'm');
  if (m < 60 * 24) return Math.floor(m / 60) + L(' sa', 'h');
  if (m < 60 * 24 * 7) return Math.floor(m / 60 / 24) + L(' gün', 'd');
  return date(at);
}

/** 0.4 → "%40" or "40%" */
export const percent = n => L('%#', '#%').replace('#', Math.round(n * 100));

export const money = n => (n === 0 ? '$0' : n < 0.01 ? L('<0,01 $', '<$0.01') : L(fixed(n, 2) + ' $', '$' + fixed(n, 2)));
