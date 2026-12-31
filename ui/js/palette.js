// Ctrl+K: one field that finds tasks, commands, files and text inside conversations.
import { api } from './api.js';
import { baseName, h, icon, later } from './dom.js';
import { guard, overlay } from './dialogs.js';
import { ago, L } from './i18n.js';
import { emit, home, openTask, S } from './state.js';
import { allCommands, fold, loadCommands, runLocal } from './commands.js';
import { fill } from './composer.js';

/** How well a text fits: 0 is best, null is no match. */
function rank(text, q) {
  const t = fold(text), at = t.indexOf(q);
  if (at === 0) return 0;
  if (at > 0) return /\W/.test(t[at - 1]) ? 1 : 2;
  // Words in any order: "test auth" finds "auth: add tests".
  return q.split(/\s+/).every(w => t.includes(w)) ? 3 : null;
}

const best = (items, q, text, most) =>
  items.map(x => [rank(text(x), q), x]).filter(([r]) => r != null).sort((a, b) => a[0] - b[0]).slice(0, most).map(([, x]) => x);

export function openPalette() {
  const input = h('input', { placeholder: L('Görev, dosya veya komut ara', 'Search tasks, files or commands'), 'aria-label': L('Ara', 'Search'), spellcheck: 'false' });
  const list = h('div.found', { role: 'listbox' });
  const box = h('div.palette', { role: 'dialog', 'aria-modal': 'true', 'aria-label': L('Ara', 'Search') }, h('label', icon('search'), input), list);
  let names = [], at = 0, asked = 0;

  const row = (glyph, text, more, run) => h('button.item', {
    role: 'option',
    onclick: guard(async () => {
      close();
      await run();
    }),
    onpointermove: e => mark([...list.querySelectorAll('.item')].indexOf(e.currentTarget)),
  }, icon(glyph), h('span.cut', text), h('span.more.cut', more));

  const mark = i => {
    const rows = [...list.querySelectorAll('.item')];
    if (!rows.length) return;
    at = (i + rows.length) % rows.length;
    rows.forEach((r, n) => r.classList.toggle('on', n === at));
    rows[at].scrollIntoView({ block: 'nearest' });
  };

  const task = t => row('turn', t.title || L('Yeni görev', 'New task'), `${baseName(home(t))}  ${ago(t.updated)}`, () => openTask(t.id));
  const start = c => (c.args ? () => fill(`/${c.name} `) : () => runLocal('/' + c.name) || fill('/' + c.name));

  function draw(found = []) {
    const q = fold(input.value.trim()), tasks = [...S.tasks.values()].sort((a, b) => b.updated - a.updated);
    const named = q ? best(tasks, q, t => t.title, 6) : [], listed = new Set(named.map(t => t.id));
    const groups = q ? [
      [L('Görevler', 'Tasks'), named.map(task)],
      [L('Komutlar', 'Commands'), best(allCommands(), q, c => `${c.name} ${c.alias} ${c.about}`, 5).map(c => row('slash', '/' + c.name, c.about, start(c)))],
      [L('Dosyalar', 'Files'), best(names, q, baseName, 6).map(n => row('file', baseName(n), n, () => emit('file', n)))],
      [L('Konuşmalarda', 'In conversations'), found.filter(f => !listed.has(f.id)).map(f => row('search', S.tasks.get(f.id)?.title || '', f.line, () => openTask(f.id)))],
    ] : [
      ['', [row('edit', L('Yeni görev', 'New task'), '', () => openTask(null)), row('gear', L('Ayarlar', 'Settings'), '', () => emit('settings'))]],
      [L('Sayfalar', 'Pages'), [['key', L('Sağlayıcılar', 'Providers'), 'providers'], ['book', L('Beceriler', 'Skills'), 'skills'], ['brush', L('Görünüm', 'Appearance'), 'look'], ['chart', L('Kullanım', 'Usage'), 'usage']].map(([glyph, name, page]) => row(glyph, name, '', () => emit('settings', page)))],
      [L('Son görevler', 'Recent tasks'), tasks.slice(0, 7).map(task)],
    ];
    list.replaceChildren(...groups.filter(([, rows]) => rows.length).flatMap(([label, rows]) => [label && h('h6', label), ...rows]).filter(Boolean));
    if (!list.children.length) list.append(h('p.quiet', L('Sonuç yok.', 'Nothing found.')));
    mark(0);
  }

  /** The text of conversations is searched on the server, once typing pauses. */
  const deep = later(180, guard(async () => {
    const q = input.value.trim(), n = ++asked;
    if (q.length < 3) return;
    const found = await api('/search?q=' + encodeURIComponent(q));
    if (n === asked && found.length) {
      const keep = at;
      draw(found);
      mark(keep);
    }
  }));

  input.oninput = () => {
    draw();
    deep();
  };
  input.onkeydown = e => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      mark(at + (e.key === 'ArrowDown' ? 1 : -1));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      list.querySelectorAll('.item')[at]?.click();
    }
  };
  const close = overlay(box);
  box.parentElement.classList.add('high');
  draw();
  input.focus({ focusVisible: false });
  loadCommands();
  if (S.open) api(`/sessions/${S.open}/files`).then(f => (names = f), () => {});
}
