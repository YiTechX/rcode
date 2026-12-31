// The list of tasks, grouped by folder.
import { api, outside } from './api.js';
import { $, baseName, copyText, glide, h, icon, iconButton, rise, slide, travel } from './dom.js';
import { confirm, guard, menu, prompt, toast } from './dialogs.js';
import { ago, L } from './i18n.js';
import { home, on, openTask, S } from './state.js';
import { asMarkdown } from './thread.js';
import { startUpdates } from './update.js';
import { startLook } from './look.js';
import { drawPet } from './pet.js';
import { conversationPage } from './share.js';

const MOD = navigator.platform.startsWith('Mac') ? '⌘' : 'Ctrl ';
/** Folders the user has closed. */
const shut = new Set(JSON.parse(localStorage.shut || '[]'));
/** Groups that show more than the first few tasks. */
const long = new Set();
const FEW = 6;

/** What has to move when the canvas gets wider or narrower. */
export const movers = () => [...document.querySelectorAll('.canvas, .dock > *, .title')];

export function toggleSidebar() {
  const side = $('#side'), hide = !document.body.classList.contains('noside');
  glide(movers(), () => document.body.classList.toggle('noside'));
  // While it leaves, it lies above the canvas that already has its new size.
  if (hide) side.style.visibility = 'visible';
  slide(side, -264, hide).then(() => (side.style.visibility = ''));
}

const putAway = () => innerWidth <= 900 && !document.body.classList.contains('noside') && toggleSidebar();

export const newTask = guard(async folder => {
  if (folder) S.folder = folder;
  await openTask(null);
});

/** Everything that can be done with a task; also used by the header. */
export function taskMenu(anchor, t, options) {
  const change = patch => api('/sessions/' + t.id, patch, 'PATCH'), { editor } = S.info;
  menu(anchor, [
    { icon: 'folder', label: L('Klasörü aç', 'Open the folder'), run: () => outside(t.id) },
    editor && { icon: 'code', label: L(`${editor} ile aç`, `Open in ${editor}`), run: () => outside(t.id, '', true) },
    '-',
    { icon: 'pin', label: t.pinned ? L('Sabitlemeyi kaldır', 'Unpin') : L('Sabitle', 'Pin'), run: () => change({ pinned: !t.pinned }) },
    {
      icon: 'edit', label: L('Yeniden adlandır', 'Rename'),
      run: async () => {
        const title = await prompt(L('Görevin adı', 'Name of the task'), t.title);
        if (title) await change({ title });
      },
    },
    {
      icon: 'copy', label: L('Konuşmayı kopyala', 'Copy the conversation'),
      run: async () => {
        await copyText(asMarkdown({ ...(t.id === S.open ? S.task : await api('/sessions/' + t.id)), title: t.title }));
        toast(L('Markdown olarak kopyalandı', 'Copied as Markdown'));
      },
    },
    {
      icon: 'share', label: L('Konuşmayı dosya yap', 'Save the conversation as a page'),
      run: async () => {
        const task = { ...(t.id === S.open ? S.task : await api('/sessions/' + t.id)), title: t.title };
        const { path } = await api(`/sessions/${t.id}/page`, { name: t.title || 'RCode', text: conversationPage(t.title || 'RCode', asMarkdown(task)) });
        toast(L(`Kaydedildi: ${path}`, `Saved: ${path}`));
      },
    },
    {
      icon: 'file', label: L('Projeyi zip yap', 'Pack the project as a zip'),
      run: async () => {
        const r = await api(`/sessions/${t.id}/zip`, {});
        toast(L(`${r.files} dosya paketlendi: ${r.path}`, `${r.files} files packed: ${r.path}`) + (r.kept ? L(`. ${r.kept} gizli anahtar dosyası dışarıda bırakıldı`, `. ${r.kept} files with keys were left out`) : ''));
      },
    },
    '-',
    { icon: 'trash', label: L('Sil', 'Delete'), bad: true, run: () => deleteTask(t) },
  ], options);
}

async function deleteTask(t) {
  const copy = t.origin && L(` Ayrı çalışma kopyası diskte kalır: ${t.workspace}`, ` The separate copy stays on disk: ${t.workspace}`);
  const text = L('Konuşma silinir. Projedeki dosyalar olduğu gibi kalır.', 'The conversation is deleted. The files of the project stay as they are.');
  if (await confirm(L('Görev silinsin mi?', 'Delete this task?'), text + (copy || ''), L('Sil', 'Delete'), 'bad')) {
    await api('/sessions/' + t.id, null, 'DELETE');
  }
}

/** What a task is up to, as a small sign in front of its name. */
function sign(t) {
  if (t.waiting) return h('i.dot.wait', { title: L('Onayını bekliyor', 'Waiting for you') });
  if (t.running) return h('i.spin', { title: L('Çalışıyor', 'Running') });
  if (S.unseen.has(t.id)) return h('i.dot', { title: L('Bitti', 'Finished') });
  return null;
}

function taskRow(t) {
  const more = iconButton('more', L('Seçenekler', 'Options'), e => taskMenu(e.currentTarget, S.tasks.get(t.id), { right: true }), { class: 'tiny' });
  return h('div.task', { class: t.id === S.open && 'on', 'data-id': t.id },
    h('button', { onclick: guard(() => openTask(t.id)), title: t.title },
      sign(t), h('span.cut.grow', t.title || L('Yeni görev', 'New task')), h('time', ago(t.updated))),
    more);
}

function group(key, label, tasks, { folder } = {}) {
  const closed = shut.has(key);
  const flip = () => {
    closed ? shut.delete(key) : shut.add(key);
    localStorage.shut = JSON.stringify([...shut]);
    render();
  };
  const all = long.has(key), hidden = tasks.length - FEW;
  return [
    h('div.proj', { class: closed && 'shut', title: folder },
      h('button', { onclick: flip, 'aria-expanded': String(!closed) }, h('span.cut', label), icon('down', 's')),
      folder && iconButton('plus', L('Bu klasörde yeni görev', 'New task in this folder'), () => newTask(folder), { class: 'tiny' })),
    ...(closed ? [] : (all ? tasks : tasks.slice(0, FEW)).map(taskRow)),
    !closed && hidden > 0 && !all && h('div.task', h('button', { onclick: () => (long.add(key), render()) }, h('span.faint', L(`${hidden} görev daha`, `${hidden} more`)))),
  ];
}

function render() {
  const all = [...S.tasks.values()].filter(t => t.title || t.running).sort((a, b) => b.updated - a.updated);
  const folders = new Map();
  for (const t of all.filter(t => !t.pinned)) {
    const f = home(t);
    folders.has(f) ? folders.get(f).push(t) : folders.set(f, [t]);
  }
  const names = [...folders.keys()].map(baseName);
  // Two folders with the same name are told apart by the one above them.
  const label = f => names.filter(n => n === baseName(f)).length > 1 ? f.split(/[\\/]/).slice(-2).join('/') : baseName(f);
  const pinned = all.filter(t => t.pinned);
  const list = $('.tasks', $('#side')), top = list.scrollTop;
  const place = e => e.getBoundingClientRect(), rows = () => [...list.querySelectorAll('[data-id]')];
  const old = new Map(rows().map(e => [e.dataset.id, place(e)])), mark = $('.on', list), from = mark && place(mark), chosen = mark?.dataset.id;
  list.replaceChildren(...[
    pinned.length ? group('*', L('Sabitlenen', 'Pinned'), pinned) : [],
    [...folders].map(([f, tasks]) => group(f, label(f), tasks, { folder: f })),
  ].flat(3).filter(Boolean));
  if (!all.length) list.append(h('p', L('Henüz görev yok', 'No tasks yet')));
  list.scrollTop = top;
  for (const e of rows()) {
    if (old.has(e.dataset.id)) travel(e, old.get(e.dataset.id));
    else if (old.size) rise(e, -8);
  }
  const now = $('.on', list);
  if (now && now.dataset.id !== chosen && old.has(now.dataset.id)) travel(now, from, { mark: true, ms: 340 });
}

export function startSidebar({ settings, palette }) {
  $('#side').append(
    h('div.brand', h('img', { src: '/icon.svg', alt: '', width: 24, height: 24 }), h('span', 'RCode'), iconButton('side', L('Kenar çubuğunu gizle', 'Hide the sidebar') + ` (${MOD}B)`, toggleSidebar)),
    h('div.nav',
      h('button', { onclick: () => newTask() }, icon('edit'), L('Yeni görev', 'New task'), h('kbd', MOD + 'N')),
      h('button', { onclick: palette }, icon('search'), L('Ara', 'Search'), h('kbd', MOD + 'K')),
      h('button', { onclick: () => settings('skills') }, icon('book'), L('Beceriler', 'Skills')),
      h('button', { onclick: () => settings('phone') }, icon('phone'), L('Telefon', 'Phone'))),
    h('div.label', L('Görevler', 'Tasks')),
    h('div.tasks'),
    h('div.foot', h('button', { onclick: () => settings() }, icon('gear'), L('Ayarlar', 'Settings'))),
  );
  startUpdates();
  startLook();
  drawPet();
  on('tasks', render);
  on('open', render);
  // In a small window it lies above the page and has done its job once something was picked.
  on('open', putAway);
  $('#main').addEventListener('pointerdown', putAway);
  // Keeps "3 min" honest.
  setInterval(render, 60_000);
  render();
}
