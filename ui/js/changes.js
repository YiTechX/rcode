// Tab with the files the agent changed in this task. A click on a line leaves a note for the next message.
import { api } from './api.js';
import { $, h, icon, iconButton } from './dom.js';
import { confirm, guard, toast } from './dialogs.js';
import { L } from './i18n.js';
import { emit, S } from './state.js';
import { attach } from './composer.js';
import { diffRows } from './markdown.js';

/** Files the user has closed or opened by hand, by task and path. */
const folds = new Map();
const LARGE = 500;

async function revert(file, force = false) {
  try {
    await api(`/sessions/${S.open}/revert`, { path: file.path, force });
  } catch (e) {
    if (e.status !== 409) throw e;
    if (await confirm(L('Yine de geri alınsın mı?', 'Undo anyway?'), e.message, L('Geri al', 'Undo'), 'bad')) await revert(file, true);
  }
}

/** Opens a small field under a line of the diff. */
function note(row, file) {
  $('.linenote', row.closest('.diff'))?.remove();
  const text = h('textarea.input', { rows: 2, placeholder: L('Bu satırla ilgili notun', 'Your note about this line') });
  const box = h('div.linenote', text, h('div', h('button.btn.small', { onclick: () => box.remove() }, L('Vazgeç', 'Cancel')), h('button.btn.small.main', { onclick: add }, L('Mesaja ekle', 'Add to the message'))));
  function add() {
    if (!text.value.trim()) return;
    const line = $('b', row).textContent, code = $('span', row).textContent;
    const removed = row.classList.contains('del') ? ' (removed line)' : '';
    attach(`${file.name}:${line}`, `Note about ${file.name}, line ${line}${removed}:\n> ${code}\n${text.value.trim()}`);
    box.remove();
    toast(L('Not bir sonraki mesaja eklendi', 'The note goes with your next message'));
  }
  text.onkeydown = e => {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.stopPropagation();
      add();
    }
    if (e.key === 'Escape') {
      e.stopPropagation();
      box.remove();
    }
  };
  row.after(box);
  text.focus();
}

function section(file) {
  const key = S.open + file.path, rows = file.diff.split('\n').length;
  const open = folds.get(key) ?? rows < LARGE;
  const node = h('section.file', { class: open && 'open' });
  const diff = h('div.diff', {
    onclick: e => {
      const row = e.target.closest('b')?.parentElement;
      if (row) note(row, file);
    },
  });
  const fill = () => (diff.firstChild || (diff.innerHTML = file.diff ? diffRows(file.diff) : ''));
  if (open) fill();
  node.append(
    h('header',
      h('button.grow', {
        'aria-expanded': String(!!open),
        onclick: e => {
          const now = node.classList.toggle('open');
          e.currentTarget.setAttribute('aria-expanded', String(now));
          folds.set(key, now);
          fill();
        },
      }, icon('turn', 's turn'), h('span.path', { title: file.name }, h('bdi', file.name)),
      file.created && h('small', L('yeni', 'new')), file.deleted && h('small', L('silindi', 'deleted')),
      h('span.num', h('span.plus', '+' + file.add), file.del > 0 && h('span.minus', ' −' + file.del))),
      !file.deleted && iconButton('file', L('Dosyayı aç', 'Open the file'), () => emit('file', file.path), { class: 'tiny' }),
      iconButton('undo', L('Bu dosyayı geri al', 'Undo this file'), guard(() => revert(file)), { class: 'tiny' })),
    diff);
  return node;
}

export default {
  icon: 'diff',
  label: L('Değişiklikler', 'Changes'),
  async draw(root) {
    // A note that is being written is not thrown away by an update.
    if ($('.linenote', root)) return;
    const id = S.open, list = await api(`/sessions/${id}/changes`);
    if (S.open !== id) return;
    const top = root.scrollTop, sum = k => list.reduce((n, f) => n + f[k], 0);
    if (!list.length) {
      root.replaceChildren(h('div.empty', icon('diff'), h('p', L('Bu görev henüz bir dosya değiştirmedi.', 'This task has not changed any file yet.'))));
      return;
    }
    const undoAll = guard(async () => {
      const text = L('Bu görevin yaptığı bütün dosya değişiklikleri silinir.', 'All file changes made by this task are removed.');
      if (!(await confirm(L('Hepsi geri alınsın mı?', 'Undo everything?'), text, L('Geri al', 'Undo'), 'bad'))) return;
      for (const f of list) await revert(f);
    });
    root.replaceChildren(
      h('div.phead', h('b', L(`${list.length} dosya`, `${list.length} ${list.length === 1 ? 'file' : 'files'}`)), h('span.num', h('span.plus', '+' + sum('add')), sum('del') > 0 && h('span.minus', ' −' + sum('del'))), h('span.grow'), h('button.btn.small', { onclick: undoAll }, L('Hepsini geri al', 'Undo all'))),
      ...list.map(section),
      h('p.hint', L('Not bırakmak için satır numarasına tıkla.', 'Click a line number to leave a note.')));
    root.scrollTop = top;
  },
};
