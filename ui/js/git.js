// Tab for Git: branch, commit, history.
import { api } from './api.js';
import { $, h, icon, iconButton } from './dom.js';
import { confirm, guard, menu, prompt, toast } from './dialogs.js';
import { ago, L } from './i18n.js';
import { S } from './state.js';
import { diffRows } from './markdown.js';
import { mergeCopy, pullRequest } from './commands.js';

const NAMES = { A: L('Yeni', 'New'), M: L('Değişti', 'Changed'), D: L('Silindi', 'Deleted'), R: L('Taşındı', 'Renamed'), U: L('Çakışma', 'Conflict') };
/** Per task: files left out of the next commit, and the message being written. */
const state = new Map();
const mine = () => state.get(S.open) || state.set(S.open, { out: new Set(), text: '', shown: null }).get(S.open);

let root, status;

const act = async body => {
  status = await api(`/sessions/${S.open}/git`, body);
  render();
};

const chosen = () => status.files.filter(f => !mine().out.has(f.path));
const pathsOf = files => files.flatMap(f => [f.path, f.old]).filter(Boolean);

/** Lets the helper model write the message. */
const write = guard(async () => {
  const box = $('textarea', root), button = $('.write', root), id = S.open;
  button.disabled = true;
  box.placeholder = L('Yazılıyor…', 'Writing…');
  try {
    const { text } = await api(`/sessions/${id}/git/message`, { files: chosen().map(f => f.path) });
    if (S.open !== id) return;
    mine().text = box.value = text;
    fit(box);
  } finally {
    button.disabled = false;
    box.placeholder = L('Ne değişti?', 'What changed?');
    commitState();
  }
});

const fit = box => {
  box.style.height = 'auto';
  box.style.height = Math.min(220, box.scrollHeight + 2) + 'px';
};

const commit = guard(async () => {
  const m = mine(), files = chosen();
  await act({ do: 'commit', text: m.text, files: pathsOf(files) });
  m.text = '';
  m.out.clear();
  render();
  toast(L(`${files.length} dosya kaydedildi`, `Committed ${files.length} files`));
});

function commitState() {
  const b = $('.commit', root), n = chosen().length;
  if (!b) return;
  b.disabled = !n || !mine().text.trim();
  b.textContent = n ? L(`Kaydet (${n} dosya)`, `Commit (${n} ${n === 1 ? 'file' : 'files'})`) : L('Kaydet', 'Commit');
}

function branchMenu(e) {
  const others = status.branches.filter(b => b !== status.branch);
  menu(e.currentTarget, [
    ...others.slice(0, 20).map(b => ({ icon: 'branch', label: b, run: () => act({ do: 'switch', name: b, create: false }) })),
    others.length && '-',
    {
      icon: 'plus', label: L('Yeni dal', 'New branch'),
      run: async () => {
        const name = await prompt(L('Yeni dal', 'New branch'), '', L('Oluştur', 'Create'), 'feature/login');
        if (name) await act({ do: 'switch', name, create: true });
      },
    },
  ], { width: 280 });
}

function fileRow(f) {
  const m = mine(), box = h('input', {
    type: 'checkbox', checked: !m.out.has(f.path), 'aria-label': f.path,
    onchange: e => {
      e.target.checked ? m.out.delete(f.path) : m.out.add(f.path);
      commitState();
    },
  });
  const discard = guard(async () => {
    const text = f.new ? L(`${f.path} silinecek. Bu geri alınamaz.`, `${f.path} will be deleted. This cannot be undone.`) : L(`${f.path} son kayıttaki haline döner. Bu geri alınamaz.`, `${f.path} goes back to the last commit. This cannot be undone.`);
    if (await confirm(L('Değişiklik silinsin mi?', 'Discard the changes?'), text, L('Sil', 'Discard'), 'bad')) await act({ do: 'discard', path: f.path });
  });
  const more = h('div.diff');
  const node = h('div.gfile', { class: m.shown === f.path && 'open' },
    h('div.gline', box, h('button.grow', { onclick: guard(show), title: f.path }, h('span.path', h('bdi', f.path)), h('small', { class: 'st-' + f.st }, NAMES[f.st])), iconButton('undo', L('Değişikliği sil', 'Discard'), discard, { class: 'tiny' })),
    more);
  async function show() {
    const now = node.classList.toggle('open');
    m.shown = now ? f.path : null;
    if (now) await load();
  }
  async function load() {
    const { diff } = await api(`/sessions/${S.open}/git/diff?path=${encodeURIComponent(f.path)}`);
    more.innerHTML = diffRows(diff) || `<div class="hunk">${L('Gösterilecek fark yok', 'Nothing to show')}</div>`;
  }
  if (m.shown === f.path) guard(load)();
  return node;
}

function render() {
  const s = status, m = mine(), top = root.scrollTop;
  if (!s.repo) {
    root.replaceChildren(h('div.empty', icon('branch'), h('p', L('Bu klasör bir Git deposu değil. Depo, değişikliklerin geçmişini tutar.', 'This folder is not a Git repository. A repository keeps the history of your changes.')), h('button.btn.main', { onclick: guard(() => act({ do: 'init' })) }, L('Depo oluştur', 'Create a repository'))));
    return;
  }
  const text = h('textarea.input', {
    rows: 2, value: m.text, placeholder: L('Ne değişti?', 'What changed?'), 'aria-label': L('Kayıt mesajı', 'Commit message'),
    oninput: e => {
      m.text = e.target.value;
      fit(e.target);
      commitState();
    },
    onkeydown: e => {
      if (e.key === 'Enter' && (e.ctrlKey || e.metaKey) && m.text.trim()) {
        e.stopPropagation();
        commit();
      }
    },
  });
  const run = body => guard(async e => {
    const b = e.currentTarget;
    b.disabled = true;
    try {
      await act(body);
    } finally {
      b.disabled = false;
    }
  });
  const isCopy = !!S.task.origin;
  root.replaceChildren(...[
    h('div.phead',
      h('button.chip', { onclick: branchMenu, 'aria-haspopup': 'menu' }, icon('branch'), h('span.cut', s.branch || L('dal yok', 'no branch')), icon('down', 's')),
      h('span.grow'),
      s.has_remote && s.remote && h('button.btn.small', { onclick: run({ do: 'pull' }), title: L('Uzaktaki kayıtları al', 'Get the commits of the remote') }, L('Al', 'Pull'), s.behind > 0 && h('span.num', s.behind)),
      s.has_remote && h('button.btn.small', { onclick: run({ do: 'push' }), title: L('Kayıtları uzak depoya gönder', 'Send your commits to the remote') }, L('Gönder', 'Push'), s.ahead > 0 && h('span.num', s.ahead)),
      isCopy ? h('button.btn.small', { onclick: guard(() => mergeCopy(S.open)) }, L('Birleştir', 'Merge')) : s.has_remote && h('button.btn.small', { onclick: guard(() => pullRequest(S.open)) }, L('İstek aç', 'Pull request'))),
    s.files.length ? h('div.gfiles', s.files.map(fileRow)) : h('p.quiet', L('Kaydedilecek değişiklik yok.', 'Nothing to commit.')),
    s.total > s.files.length && h('p.hint', L(`${s.total - s.files.length} dosya daha`, `${s.total - s.files.length} more files`)),
    s.files.length > 0 && h('div.gcommit', text, h('div', h('button.btn.write', { onclick: write }, L('Mesajı yaz', 'Write it for me')), h('button.btn.main.commit', { onclick: commit }))),
    s.log.length > 0 && h('h5', L('Geçmiş', 'History')),
    ...s.log.map(c => h('div.glog', h('span.cut.grow', c.msg), h('time', ago(c.at)), h('code', c.id))),
  ].filter(Boolean));
  root.scrollTop = top;
  if (s.files.length) {
    commitState();
    fit(text);
  }
}

export default {
  icon: 'branch',
  label: 'Git',
  async draw(body, options) {
    root = body;
    const typing = root.contains(document.activeElement) && document.activeElement.tagName === 'TEXTAREA';
    const id = S.open, s = await api(`/sessions/${id}/git`);
    if (S.open !== id || !root.isConnected) return;
    status = s;
    const at = typing && document.activeElement.selectionStart;
    render();
    if (typing) {
      const t = $('textarea', root);
      t?.focus();
      t?.setSelectionRange(at, at);
    }
    if (options.write && s.repo && s.files.length) write();
  },
};
