// Where messages are written, and the cards that rise above it: approvals, questions, the queue.
import { api } from './api.js';
import { $, baseName, h, icon, iconButton, later, onEnter, segments, svg, toggle } from './dom.js';
import { closePop, guard, menu, pickFolder, popover, toast } from './dialogs.js';
import { L, short } from './i18n.js';
import { change, contextSize, createTask, current, draft, emit, MODES, modeIcon, on, openTask, provider, S, saveConfig, send, setup } from './state.js';
import { fold, loadCommands, matching, modeMenu, runLocal } from './commands.js';
import { diffRows } from './markdown.js';

const MOD = navigator.platform.startsWith('Mac') ? '⌘' : 'Ctrl';
let area, wrap, box, bits, chips, button, list = null, picked = 0;
let files = { task: null, names: [] };

// ---------- sending ----------

async function submit() {
  const d = draft(), text = d.text.trim();
  if (!text && !d.images.length && !d.attachments.length) return;
  closeList();
  if (text.startsWith('!') && text.length > 1) {
    const id = S.open || (await createTask('')).id;
    if (!S.open) await openTask(id);
    clear();
    return emit('shell', { cmd: text.slice(1).trim(), attach: true });
  }
  const done = runLocal(text);
  if (done) {
    clear();
    return done;
  }
  const from = S.open || '';
  const message = { text, images: d.images, attachments: d.attachments };
  let id = from;
  if (!id) {
    if (!S.cfg.providers.length) throw new Error(L('Önce bir model bağla', 'Connect a model first'));
    id = (await createTask(text)).id;
  }
  S.drafts.delete(from);
  try {
    if (!from) await openTask(id);
    else refresh();
    await send(id, message);
  } catch (e) {
    // Nothing typed is lost when sending fails.
    S.drafts.set(id, { ...message });
    refresh();
    throw e;
  }
}

function clear() {
  S.drafts.delete(S.open || '');
  refresh();
}

/** Puts text into the composer, for example after going back to a message. */
export function fill(text, images = []) {
  Object.assign(draft(), { text, images });
  refresh();
  area.focus();
  area.setSelectionRange(text.length, text.length);
}

export function attach(title, text, glyph = 'file') {
  draft().attachments.push({ title, text, glyph });
  refresh();
  area.focus();
}
export function attachPicture(src) {
  draft().images.push(src);
  refresh();
}

/** Adds a file mention to the text. */
export function mention(path) {
  const d = draft();
  fill(d.text + (d.text && !/\s$/.test(d.text) ? ' ' : '') + '@' + path + ' ', d.images);
}

// ---------- pictures and files ----------

const read = (file, how) => new Promise((ok, bad) => {
  const r = new FileReader();
  r.onload = () => ok(r.result);
  r.onerror = () => bad(r.error);
  r[how](file);
});

/** Large pictures are scaled down: models do not see more, but every request would carry it. */
async function shrink(file) {
  const img = await createImageBitmap(file), k = Math.min(1, 1568 / Math.max(img.width, img.height));
  if (k === 1 && file.size < 700_000) return read(file, 'readAsDataURL');
  const c = h('canvas', { width: Math.round(img.width * k), height: Math.round(img.height * k) });
  c.getContext('2d').drawImage(img, 0, 0, c.width, c.height);
  return c.toDataURL('image/jpeg', 0.86);
}

const take = guard(async list => {
  const d = draft();
  for (const f of list) {
    if (/^image\/(png|jpe?g|gif|webp)$/.test(f.type)) d.images.push(await shrink(f));
    else if (f.size > 300_000) toast(L(`${f.name} çok büyük`, `${f.name} is too large`));
    else {
      const text = await read(f, 'readAsText');
      if (text.includes('\0')) toast(L(`${f.name} bir metin dosyası değil`, `${f.name} is not a text file`));
      else d.attachments.push({ title: f.name, text });
    }
  }
  const { provider: id, model } = setup(), p = provider(id);
  if (d.images.length && p && !(p.info?.[model]?.vision ?? p.vision)) toast(L('Seçili model görüntü görmüyor olabilir', 'The selected model may not see images'));
  refresh();
});

function choose() {
  const i = h('input', { type: 'file', multiple: true });
  i.onchange = () => take(i.files);
  i.click();
}

// ---------- commands and mentions ----------

function closeList() {
  list?.remove();
  list = null;
}

function showList(items, pick) {
  if (!items.length) return closeList();
  const fresh = h('div.suggest', { role: 'listbox' });
  picked = 0;
  items.forEach((x, i) => fresh.append(x.row(i === 0)));
  [...fresh.children].forEach((b, i) => {
    b.onpointermove = () => mark(i);
    b.onpointerdown = e => {
      e.preventDefault();
      pick(items[i].value);
    };
  });
  if (list) {
    fresh.style.animation = 'none';
    list.replaceWith(fresh);
  } else wrap.append(fresh);
  // On the home screen the list opens downwards and ends before the window does.
  if (!S.open) fresh.style.maxHeight = Math.max(160, Math.min(400, innerHeight - fresh.getBoundingClientRect().top - 14)) + 'px';
  list = fresh;
  list.pick = () => pick(items[picked].value);
}

function mark(i) {
  const rows = [...list.children];
  picked = (i + rows.length) % rows.length;
  rows.forEach((b, n) => b.classList.toggle('on', n === picked));
  rows[picked].scrollIntoView({ block: 'nearest' });
}

const suggest = guard(async () => {
  const before = area.value.slice(0, area.selectionStart);
  const command = before.match(/^\/([^\s/]*)$/), file = before.match(/(?:^|\s)@([^\s@]*)$/);
  if (command) {
    await loadCommands();
    const row = c => on => h('button', { type: 'button', role: 'option', class: on && 'on' }, h('b.cut', '/' + c.name, ' ', h('em', c.args)), h('span', c.about));
    showList(matching(command[1]).map(c => ({ value: c, row: row(c) })), c => {
      closeList();
      if (c.args) return fill(`/${c.name} `, draft().images);
      draft().text = '/' + c.name;
      guard(submit)();
    });
  } else if (file && S.open) {
    if (files.task !== S.open) files = { task: S.open, names: await api(`/sessions/${S.open}/files`) };
    const q = fold(file[1]);
    const near = n => (fold(baseName(n)).startsWith(q) ? 0 : fold(baseName(n)).includes(q) ? 1 : 2);
    const hits = files.names.filter(n => fold(n).includes(q)).sort((a, b) => near(a) - near(b) || a.length - b.length).slice(0, 30);
    const row = n => on => h('button.file', { type: 'button', role: 'option', class: on && 'on' }, icon('file', 's'), h('b', baseName(n)), h('span.cut', n));
    showList(hits.map(n => ({ value: n, row: row(n) })), n => {
      closeList();
      const at = before.length - file[1].length, rest = area.value.slice(area.selectionStart);
      fill(before.slice(0, at) + n + ' ' + rest, draft().images);
    });
  } else closeList();
});

/** The list of file names is read again once the agent has changed something. */
export const forgetFiles = () => (files.task = null);

// ---------- model ----------

function modelMenu(anchor) {
  const now = setup(), many = S.cfg.providers.reduce((n, p) => n + p.models.length, 0) > 8;
  const find = h('input.input', { placeholder: L('Model ara', 'Search models'), 'aria-label': L('Model ara', 'Search models') });
  const rows = h('div.models');
  const draw = () => {
    const q = fold(find.value);
    rows.replaceChildren(...S.cfg.providers.flatMap(p => {
      const hits = p.models.filter(m => fold(m).includes(q)).slice(0, 80);
      return hits.length ? [h('h6', p.name), ...hits.map(m => h('button.item', {
        onclick: guard(async () => {
          closePop();
          await change({ provider: p.id, model: m });
        }),
      }, h('span.cut.grow', m), h('small', p.info?.[m]?.context ? short(p.info[m].context) : ''), p.id === now.provider && m === now.model && icon('check', 's tick')))] : [];
    }));
  };
  find.oninput = draw;
  onEnter(find, () => $('.item', rows)?.click());
  draw();
  const effort = segments([['', L('Otomatik', 'Auto')], ['low', L('Düşük', 'Low')], ['medium', L('Orta', 'Medium')], ['high', L('Yüksek', 'High')]], S.cfg.effort, guard(v => saveConfig({ effort: v })));
  const edit = h('button.item', { onclick: () => (closePop(), emit('settings', 'providers')) }, icon('gear'), L('Modelleri düzenle', 'Edit the list'));
  if (popover(anchor, [many && find, rows, h('div.effort', h('span', L('Düşünme', 'Thinking')), effort), edit].filter(Boolean), { width: 380, right: true })) {
    many && find.focus({ focusVisible: false });
  }
}

/** Small circle that fills up with the context window. */
function ring(t) {
  const part = Math.min(1, (t.context || 0) / contextSize(t.provider, t.model));
  const shape = svg(`<svg class="ring${part > 0.7 ? ' high' : ''}" viewBox="0 0 20 20"><circle cx="10" cy="10" r="7.500"/><circle cx="10" cy="10" r="7.500" pathLength="100" stroke-dasharray="${part * 100} 100"/></svg>`);
  return h('button.ib', { onclick: guard(() => runLocal('/context')), title: L(`Bağlamın %${Math.round(part * 100)} kadarı dolu`, `${Math.round(part * 100)}% of the context is used`), 'aria-label': L('Bağlam', 'Context') }, shape);
}

// ---------- drawing ----------

function drawChips() {
  const t = setup(), p = provider(t.provider);
  chips.replaceChildren(
    iconButton('plus', L('Dosya veya görüntü ekle', 'Add a file or picture'), choose),
    h('button.chip', { class: 'm-' + t.mode, title: `${MODES[t.mode][1]} (Shift+Tab)`, onclick: e => modeMenu(e.currentTarget), 'data-mode': '' }, modeIcon(t.mode), MODES[t.mode][0]),
    h('span.grow'),
    S.open && t.context ? ring(t) : '',
    h('button.chip', { title: p?.name || '', onclick: e => modelMenu(e.currentTarget), 'data-model': '' }, h('span.cut', t.model ? t.model.split('/').pop() : L('Model seç', 'Choose a model')), icon('down', 's')),
    button,
  );
}

function drawButton() {
  const t = current(), d = draft();
  const empty = !d.text.trim() && !d.images.length && !d.attachments.length;
  const halt = t?.running && empty;
  button.className = 'send' + (halt ? ' halt' : '');
  button.disabled = empty && !halt;
  button.title = halt ? L('Durdur (Esc)', 'Stop (Esc)') : t?.running ? L('Sıraya al', 'Add to the queue') : L('Gönder', 'Send');
  button.setAttribute('aria-label', button.title);
}

function refresh() {
  const d = draft();
  if (area.value !== d.text) area.value = d.text;
  area.style.height = 'auto';
  area.style.height = area.scrollHeight + 'px';
  const drop = (from, x) => () => {
    from.splice(from.indexOf(x), 1);
    refresh();
  };
  bits.replaceChildren(
    ...d.images.map(src => h('div.bit.pic', h('img', { src, alt: '' }), iconButton('close', L('Kaldır', 'Remove'), drop(d.images, src)))),
    ...d.attachments.map(a => h('div.bit', icon(a.glyph || 'file', 's'), h('span.cut', a.title), iconButton('close', L('Kaldır', 'Remove'), drop(d.attachments, a), { class: 'tiny' }))),
  );
  bits.hidden = !d.images.length && !d.attachments.length;
  drawButton();
}

export function createComposer() {
  const t = current(), running = t?.running;
  area = h('textarea', {
    rows: 1, spellcheck: 'false', 'aria-label': L('Mesaj', 'Message'),
    placeholder: S.open ? (running ? L('Sıradaki mesajı yaz', 'Write the next message') : L('Mesaj yaz', 'Write a message')) : L('Ne yapılacağını anlat, komutlar için / yaz', 'Describe the work, or type / for commands'),
    oninput: () => {
      draft().text = area.value;
      refresh();
      suggest();
    },
    onkeydown: keys,
    onblur: () => setTimeout(closeList, 120),
    onpaste: e => {
      const pasted = [...e.clipboardData.files];
      if (!pasted.length) return;
      e.preventDefault();
      take(pasted);
    },
  });
  bits = h('div.bits');
  chips = h('div.bar');
  button = h('button.send', { onclick: guard(() => (button.classList.contains('halt') ? stop() : submit())) }, icon('arrow'));
  box = h('div.comp', {
    ondragover: e => (e.preventDefault(), box.classList.add('drop')),
    ondragleave: () => box.classList.remove('drop'),
    ondrop: e => {
      e.preventDefault();
      box.classList.remove('drop');
      take([...e.dataTransfer.files]);
    },
  }, bits, area, chips);
  drawChips();
  // The height can only be measured on the page.
  requestAnimationFrame(refresh);
  // The list of commands opens next to the box, which would cut it off.
  wrap = h('div.compose', box);
  return wrap;
}

export const focusComposer = () => area?.focus({ focusVisible: false });
export const stop = () => S.open && api(`/sessions/${S.open}/stop`, {});

function keys(e) {
  if (list) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      return mark(picked + (e.key === 'ArrowDown' ? 1 : -1));
    }
    if (e.key === 'Enter' || e.key === 'Tab') {
      e.preventDefault();
      return list.pick();
    }
    if (e.key === 'Escape') {
      e.stopPropagation();
      return closeList();
    }
  }
  if (e.key === 'Tab' && e.shiftKey) {
    e.preventDefault();
    const all = Object.keys(MODES), next = all[(all.indexOf(setup().mode) + 1) % all.length];
    // Full access is never reached by accident.
    return guard(change)({ mode: next === 'full' ? 'plan' : next });
  }
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && !e.ctrlKey && !e.metaKey) {
    e.preventDefault();
    return guard(submit)();
  }
  if (e.key === 'ArrowUp' && !area.value) {
    const last = S.task?.messages.findLast(m => m.role === 'user' && !m.auto);
    if (last) {
      e.preventDefault();
      fill(last.text);
    }
  }
}

// ---------- folder row on the home screen ----------

export function folderRow() {
  const row = h('div.where');
  const draw = () => {
    const f = S.info.folders.find(f => f.path === S.folder);
    const pick = guard(async () => {
      const path = await pickFolder(S.folder);
      if (!path) return;
      const { branch } = await api('/fs?path=' + encodeURIComponent(path));
      S.info.folders = [{ path, branch }, ...S.info.folders.filter(x => x.path !== path)];
      choose(path, branch)();
    });
    const choose = (path, branch) => () => {
      S.folder = path;
      S.separate &&= !!branch;
      draw();
      emit('folder');
    };
    const list = e => menu(e.currentTarget, [
      ...S.info.folders.slice(0, 8).map(x => ({ icon: 'folder', label: baseName(x.path), about: x.path, on: x.path === S.folder, run: choose(x.path, x.branch) })),
      S.info.folders.length && '-',
      { icon: 'plus', label: L('Yeni proje', 'New project'), about: L('Kendine ait yeni bir klasörde başlar', 'Starts in a new folder of its own'), on: !S.folder, run: choose('') },
      { icon: 'folder', label: L('Klasör aç', 'Open a folder'), run: pick },
    ], { width: 340 });
    row.replaceChildren(...[
      h('button.chip', { onclick: list, title: S.folder }, icon('folder'), h('span.cut', S.folder ? baseName(S.folder) : L('Yeni proje', 'New project')), icon('down', 's')),
      f?.branch && h('span.chip', { style: 'pointer-events:none' }, icon('branch'), h('span.cut', f.branch)),
      h('span.grow'),
      f?.branch && h('label.chip', { title: L('Asıl klasöre dokunmadan ayrı bir dalda çalışır', 'Works on a branch of its own and leaves the folder alone') }, L('Ayrı kopyada', 'Separate copy'), toggle(S.separate, v => (S.separate = v), L('Ayrı kopyada çalış', 'Work in a separate copy'))),
    ].filter(Boolean));
  };
  draw();
  return row;
}

// ---------- cards ----------

const decide = guard((id, decision, more) => api(`/sessions/${S.open}/approve`, { id, decision, ...more }));

/** Allows the request on top; bound to Ctrl+Enter. */
export function allowFirst() {
  const c = S.task?.approvals[0];
  if (!c || c.tool === 'ask_user') return false;
  decide(c.id, 'once');
  return true;
}

function questionCard(c) {
  const answer = h('input.input', { placeholder: L('Kendi yanıtını yaz', 'Write your own answer'), 'aria-label': c.title });
  const give = text => text && decide(c.id, 'answer', { note: text });
  onEnter(answer, () => give(answer.value.trim()));
  return h('div.card', { 'data-id': c.id },
    h('div.head', icon('help'), h('span', c.title)),
    c.options.length > 0 && h('div.opts', c.options.map((o, i) => h('button', { onclick: () => give(o) }, h('kbd', i + 1), o))),
    h('div.acts', answer, h('button.btn.main', { onclick: () => give(answer.value.trim()) }, L('Yanıtla', 'Answer')), h('button.btn', { onclick: () => decide(c.id, 'deny') }, L('Geç', 'Skip'))));
}

function approvalCard(c) {
  const diff = c.detail.startsWith('--- ') || /^@@ /m.test(c.detail);
  const note = h('input.input', { placeholder: L('Bunun yerine ne yapsın?', 'What should it do instead?'), 'aria-label': L('Reddetme notu', 'Note for declining') });
  const deny = () => decide(c.id, 'deny', { note: note.value.trim() });
  onEnter(note, deny);
  const command = c.tool === 'run_command';
  // The rule covers the program and its first word, such as "npm test"; it does not allow chained commands.
  const rule = command && /^[\w./-]+( [\w:./-]+)*$/.test(c.detail.trim()) ? c.detail.trim() : '';
  const more = e => menu(e.currentTarget, [
    { icon: 'check', label: L('Bu görevde hep izin ver', 'Always allow in this task'), run: () => decide(c.id, 'always') },
    rule && { icon: 'folder', label: L('Bu projede hep izin ver', 'Always allow in this project'), about: rule, run: () => decide(c.id, 'project', { rule }) },
  ]);
  // Turbo only asks about what can do harm, so there the reason is a warning.
  return h('div.card', { 'data-id': c.id, class: setup().mode === 'turbo' && 'risk' },
    h('div.head', icon(command ? 'terminal' : diff ? 'edit' : c.tool.startsWith('browser') || c.tool.startsWith('web') ? 'globe' : 'warn'), h('span.cut', c.title), h('small', c.why)),
    c.detail && (diff ? h('div.diff', { html: diffRows(c.detail) }) : h('pre', c.detail)),
    h('div.acts',
      h('button.btn.main', { onclick: () => decide(c.id, 'once') }, L('İzin ver', 'Allow'), h('kbd', `${MOD} ↵`)),
      h('button.btn', { onclick: more, 'aria-haspopup': 'menu' }, L('Hep', 'Always'), icon('down', 's')),
      note,
      h('button.btn', { onclick: deny }, L('Reddet', 'Decline'))));
}

/** Draws the cards that belong to the open task, without disturbing one that is being typed in. */
export function drawCards(root) {
  const all = S.task?.approvals || [], c = all[0], old = $('.card', root);
  if (old?.dataset.id !== c?.id) {
    old?.remove();
    if (c) wrap.before(c.tool === 'ask_user' ? questionCard(c) : approvalCard(c));
  }
  $('.queued', root)?.remove();
  const q = S.queue.get(S.open);
  if (q) {
    const back = () => {
      S.queue.delete(S.open);
      fill(q.text, q.images);
      drawCards(root);
    };
    wrap.before(h('div.queued', h('span.cut.grow', L('Sırada: ', 'Next: ') + (q.text || L('görüntü', 'picture'))), iconButton('edit', L('Düzenle', 'Edit'), back, { class: 'tiny' }), iconButton('close', L('Vazgeç', 'Cancel'), () => (S.queue.delete(S.open), drawCards(root)), { class: 'tiny' })));
  }
}

// ---------- following the state ----------

const redraw = later(0, () => {
  if (!area?.isConnected) return;
  drawChips();
  drawButton();
  area.placeholder = !S.open ? area.placeholder : current()?.running ? L('Sıradaki mesajı yaz', 'Write the next message') : L('Mesaj yaz', 'Write a message');
});
on('tasks', redraw);
on('config', redraw);
on('pick-model', () => modelMenu($('[data-model]', chips)));
