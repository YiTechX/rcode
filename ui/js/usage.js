// Usage page of the settings: tokens per day, and what each model cost.
import { api } from './api.js';
import { h, segments } from './dom.js';
import { L, money, percent, short } from './i18n.js';
import { price, provider } from './state.js';

const HOUR = 3_600_000;
const DAYS = [[7, L('7 gün', '7 days')], [30, L('30 gün', '30 days')], [90, L('90 gün', '90 days')]];
let days = 7;

const nameOf = key => {
  const i = key.indexOf('/');
  return { id: key.slice(0, i), model: key.slice(i + 1), from: provider(key.slice(0, i))?.name || L('silinmiş sağlayıcı', 'removed provider') };
};

/** Tokens per day, oldest first, in local time. */
function perDay(table) {
  const today = new Date().setHours(0, 0, 0, 0);
  const list = Array.from({ length: days }, (_, i) => {
    const d = new Date(today);
    d.setDate(d.getDate() - (days - 1 - i));
    return { at: d.getTime(), input: 0, output: 0, requests: 0 };
  });
  const find = new Map(list.map(d => [d.at, d])), models = new Map();
  for (const [hour, row] of Object.entries(table)) {
    const d = find.get(new Date(hour * HOUR).setHours(0, 0, 0, 0));
    if (!d) continue;
    for (const [key, [input, output, cached, requests]] of Object.entries(row)) {
      d.input += input;
      d.output += output;
      d.requests += requests;
      const m = models.get(key) || [0, 0, 0, 0];
      [input, output, cached, requests].forEach((n, i) => (m[i] += n));
      models.set(key, m);
    }
  }
  return { list, models };
}

/** Rounds up to 1, 2 or 5 times a power of ten. */
function ceiling(n) {
  const p = 10 ** Math.floor(Math.log10(Math.max(n, 1)));
  return [1, 2, 5, 10].map(k => k * p).find(x => x >= n);
}

function chart(list) {
  const top = ceiling(Math.max(...list.map(d => d.input + d.output), 1000));
  const day = (at, o) => new Date(at).toLocaleDateString(L('tr', 'en'), o);
  const tip = h('div.tip', { hidden: true });
  const show = (e, d) => {
    const bar = e.currentTarget, plot = bar.parentElement;
    tip.replaceChildren(h('b', short(d.input + d.output)), h('span', day(d.at, { weekday: 'long', day: 'numeric', month: 'long' })), h('span', L(`${short(d.input)} giriş, ${short(d.output)} çıkış`, `${short(d.input)} in, ${short(d.output)} out`)));
    tip.hidden = false;
    const x = bar.offsetLeft + bar.offsetWidth / 2, half = tip.offsetWidth / 2;
    tip.style.left = Math.max(half, Math.min(plot.offsetWidth - half, x)) + 'px';
  };
  const hide = () => (tip.hidden = true);
  // Only as many dates as fit side by side.
  const every = Math.ceil(days / 7);
  return h('div.chart',
    h('div.scale', h('span', short(top)), h('span', short(top / 2)), h('span', '0')),
    h('div.plot', { onpointerleave: hide },
      h('i'), h('i'), h('i'),
      list.map((d, i) => h('button.col', {
        onpointerenter: e => show(e, d), onfocus: e => show(e, d), onblur: hide,
        'aria-label': `${day(d.at, { day: 'numeric', month: 'long' })}: ${short(d.input + d.output)}`,
      }, h('span', { style: `height:${((d.input + d.output) / top) * 100}%` }), (days - 1 - i) % every === 0 && h('small', day(d.at, { day: 'numeric', month: 'short' })))),
      tip));
}

/** Builds the page. `ask` opens a small dialog for the price of a model. */
export async function usagePage(root, ask) {
  const table = await api('/usage');
  const draw = () => {
    const { list, models } = perDay(table), rows = [...models].sort((a, b) => b[1][0] - a[1][0]);
    const cost = ([key, [input, output]]) => {
      const { id, model } = nameOf(key), p = price(id, model);
      return p && (input * p[0] + output * p[1]) / 1e6;
    };
    const total = rows.reduce((n, r) => n + (cost(r) || 0), 0), unknown = rows.some(r => cost(r) == null);
    const sum = k => list.reduce((n, d) => n + d[k], 0);
    const cached = rows.reduce((n, [, m]) => n + m[2], 0);
    const fact = (value, label) => h('div', h('b', value), h('span', label));
    const range = h('div.range', segments(DAYS, days, v => {
      days = v;
      draw();
    }));
    if (!rows.length) {
      root.replaceChildren(range, h('p.quiet', L('Bu aralıkta kullanım yok. İlk görevinden sonra belirteçler ve maliyet burada görünür.', 'No use in this period. Tokens and cost show up here after your first task.')));
      return;
    }
    root.replaceChildren(
      range,
      h('div.facts', fact(short(sum('input') + sum('output')), L('belirteç', 'tokens')), fact(String(sum('requests')), L('istek', 'requests')),
        fact(unknown && !total ? '–' : money(total), unknown ? L('bilinen maliyet', 'known cost') : L('maliyet', 'cost')),
        fact(sum('input') ? percent(cached / sum('input')) : '–', L('önbellekten', 'from cache'))),
      chart(list),
      h('table.models-used',
        h('thead', h('tr', h('th', 'Model'), h('th.num', L('Giriş', 'Input')), h('th.num', L('Çıkış', 'Output')), h('th.num', L('Maliyet', 'Cost')))),
        h('tbody', rows.map(r => {
          const { id, model, from } = nameOf(r[0]), c = cost(r);
          return h('tr', h('td', h('span.cut', { title: model }, model), h('small.cut', from)), h('td.num', short(r[1][0])), h('td.num', short(r[1][1])),
            h('td.num', h('button', { onclick: () => ask(id, model, draw), title: L('Fiyatı değiştir', 'Change the price') }, c == null ? L('Fiyat gir', 'Set price') : money(c))));
        }))),
      h('p.hint', L('Maliyet, sağlayıcının bildirdiği fiyatlarla hesaplanan bir tahmindir. Önbellek indirimi hesaba katılmaz.', 'The cost is an estimate from the prices the provider reports. Discounts for cached input are not included.')));
  };
  draw();
}
