// Tab with the files of the folder: a tree, a viewer and a small editor.
import { api, outside, picture } from './api.js';
import { $, baseName, copyText, h, icon, iconButton } from './dom.js';
import { confirm, guard, toast } from './dialogs.js';
import { L } from './i18n.js';
import { emit, S } from './state.js';
import { mention } from './composer.js';
import { colour, escape, languageOf } from './markdown.js';
import { fold } from './commands.js';
import { size } from './card.js';

/** Per task: open folders and the file on screen. */
const state = new Map();
const mine = () => state.get(S.open) || state.set(S.open, { open: new Set(), file: null }).get(S.open);
let root, editing = false;

const get = (what, path) => api(`/sessions/${S.open}/${what}?path=${encodeURIComponent(path)}`);
const join = (dir, name) => (dir === '.' ? name : `${dir}/${name}`);

// ---------- tree ----------

async function level(dir, depth) {
  const { items, more } = await get('tree', dir), m = mine();
  const rows = [];
  for (const { name, dir: isDir } of items) {
    const path = join(dir, name), style = `--d:${depth}`;
    if (!isDir) {
      rows.push(h('button.tline', { style, onclick: guard(() => openFile(path)), title: path }, icon('file', 's'), h('span.cut', name)));
      continue;
    }
    const inner = h('div');
    const line = h('button.tline.dir', {
      style, 'aria-expanded': String(m.open.has(path)),
      onclick: guard(async () => {
        const now = !m.open.has(path);
        now ? m.open.add(path) : m.open.delete(path);
        line.setAttribute('aria-expanded', String(now));
        inner.replaceChildren(...(now ? await level(path, depth + 1) : []));
      }),
    }, icon('turn', 's turn'), h('span.cut', name));
    if (m.open.has(path)) inner.append(...(await level(path, depth + 1).catch(() => [])));
    rows.push(line, inner);
  }
  if (more) rows.push(h('p.hint', L(`${more} öğe daha`, `${more} more items`)));
  return rows;
}

async function showTree() {
  editing = false;
  mine().file = null;
  const find = h('input.input', { placeholder: L('Dosya bul', 'Find a file'), 'aria-label': L('Dosya bul', 'Find a file'), spellcheck: 'false' });
  const list = h('div.tree');
  let names = null;
  const draw = guard(async () => {
    const q = fold(find.value.trim());
    if (!q) return list.replaceChildren(...(await level('.', 0)));
    names ||= await api(`/sessions/${S.open}/files`);
    const near = n => (fold(baseName(n)).startsWith(q) ? 0 : fold(baseName(n)).includes(q) ? 1 : 2);
    const hits = names.filter(n => fold(n).includes(q)).sort((a, b) => near(a) - near(b) || a.length - b.length).slice(0, 100);
    list.replaceChildren(...(hits.length ? hits.map(n => h('button.tline', { onclick: guard(() => openFile(n)), title: n }, icon('file', 's'), h('span.cut', h('b', baseName(n)), ' ', h('span.faint', n)))) : [h('p.quiet', L('Eşleşen dosya yok.', 'No file matches.'))]));
  });
  find.oninput = draw;
  find.onkeydown = e => {
    if (e.key === 'Enter') $('.tline', list)?.click();
  };
  root.replaceChildren(h('div.phead', find), list);
  await draw();
}

// ---------- one file ----------

async function openFile(path, line) {
  editing = false;
  // Tools report full paths; inside the folder the short form is enough.
  const ws = S.task.workspace;
  if (path.startsWith(ws)) path = path.slice(ws.length).replace(/^[\\/]/, '');
  const f = await get('file', path);
  mine().file = path;
  const head = h('div.phead', iconButton('turn', L('Dosyalara dön', 'Back to the files'), guard(showTree), { class: 'back' }), h('span.path.grow', { title: path }, h('bdi', path)));
  const add = (...buttons) => head.append(...buttons);
  if (/\.(html?|svg)$/i.test(path)) add(iconButton('eye', L('Önizle', 'Preview'), () => emit('panel', { tab: 'preview', what: path })));
  add(iconButton('plus', L('Mesaja ekle', 'Mention in the message'), () => mention(path)), iconButton('folder', L('Klasörde göster', 'Show in the folder'), guard(() => outside(S.open, path))), iconButton('copy', L('Yolu kopyala', 'Copy the path'), e => copyText(path, e.currentTarget)));
  const { editor } = S.info, show = h('button.btn', { onclick: guard(() => outside(S.open, path)) }, L('Klasörde göster', 'Show in the folder'));
  if (f.text != null && editor) add(iconButton('code', L(`${editor} ile aç`, `Open in ${editor}`), guard(() => outside(S.open, path, true))));
  if (f.image) root.replaceChildren(head, h('div.picture', h('img', { src: f.image, alt: path }), h('p.hint', size(f.size))));
  else if (f.media === 'pdf') {
    const at = await api(`/sessions/${S.open}/preview`, { what: path });
    root.replaceChildren(head, h('iframe.pdf', { src: at.origin + at.path, title: path }));
  } else if (f.media) {
    const src = picture(S.open, 'raw?path=' + encodeURIComponent(path));
    root.replaceChildren(head, h('div.picture', f.media === 'image' ? h('img', { src, alt: path }) : h(f.media, { src, controls: true }), h('p.hint', size(f.size))));
  } else if (f.text == null) root.replaceChildren(head, h('div.empty', icon('file'), h('p', f.big ? L(`Bu dosya burada göstermek için çok büyük (${size(f.size)}).`, `This file is too large to show here (${size(f.size)}).`) : L('Bu dosya metin değil.', 'This file is not text.')), show));
  else {
    add(iconButton('edit', L('Düzenle', 'Edit'), () => editFile(path, f.text)));
    const rows = f.text.replace(/\n$/, '').split('\n').length;
    // Colouring very long files would block the window for a moment.
    const code = f.text.length < 200_000 ? colour(f.text, languageOf(path)) : escape(f.text);
    const source = h('div.source', h('pre.nums', { 'aria-hidden': 'true' }, Array.from({ length: rows }, (_, i) => i + 1).join('\n')), h('pre', { html: code }));
    root.replaceChildren(head, source);
    root.scrollTop = 0;
    if (line) {
      const height = parseFloat(getComputedStyle($('pre', source)).lineHeight);
      source.append(h('i.mark', { style: `top:${(line - 1) * height + 10}px;height:${height}px` }));
      root.scrollTop = Math.max(0, line * height - root.clientHeight / 2);
    }
  }
}

function editFile(path, base) {
  editing = true;
  const text = h('textarea.editor', { value: base, spellcheck: 'false', 'aria-label': path });
  const save = guard(async () => {
    await api(`/sessions/${S.open}/file`, { path, text: text.value, base });
    toast(L('Kaydedildi', 'Saved'));
    await openFile(path);
  });
  const leave = guard(async () => {
    if (text.value === base || (await confirm(L('Değişiklikler bırakılsın mı?', 'Discard your edit?'), L('Yazdıkların kaydedilmedi.', 'What you wrote is not saved.'), L('Bırak', 'Discard'), 'bad'))) await openFile(path);
  });
  text.onkeydown = e => {
    if ((e.ctrlKey || e.metaKey) && e.key === 's') {
      e.preventDefault();
      save();
    } else if (e.key === 'Tab' && !e.shiftKey) {
      e.preventDefault();
      // Keeps the browser's own undo history.
      document.execCommand('insertText', false, /\n\t/.test(base) ? '\t' : '  ');
    } else if (e.key === 'Escape') {
      e.stopPropagation();
      leave();
    }
  };
  root.replaceChildren(h('div.phead', h('span.path.grow', h('bdi', path)), h('button.btn.small', { onclick: leave }, L('Vazgeç', 'Cancel')), h('button.btn.small.main', { onclick: save }, L('Kaydet', 'Save'))), text);
  text.focus();
  text.setSelectionRange(0, 0);
  root.scrollTop = 0;
}

export default {
  icon: 'folder',
  label: L('Dosyalar', 'Files'),
  async draw(body, { path, again }) {
    root = body;
    if (path) {
      const [, name, line] = path.match(/^(.*?)(?::(\d+))?$/);
      return openFile(name, +line || 0);
    }
    // An update from the agent must not disturb someone who is editing or reading.
    if (again && (editing || document.activeElement === $('input', root) || mine().file)) return;
    const { file } = mine();
    return file ? openFile(file).catch(showTree) : showTree();
  },
};
