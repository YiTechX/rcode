// The conversation: messages, the work between them, and what is happening right now.
import { api, picture } from './api.js';
import { $, baseName, copyText, h, icon, iconButton, rise } from './dom.js';
import { cancel, confirm, guard, menu, overlay, sheet } from './dialogs.js';
import { duration, L } from './i18n.js';
import { emit, on, openTask, S, send } from './state.js';
import { diffRows, markdown } from './markdown.js';
import './card.js';
import { fill, forgetFiles } from './composer.js';
import { Follow } from './follow.js';
import { Stream } from './stream.js';

/** Icon, text when done, text while running. */
const TOOLS = {
  read_file: ['file', L('Okundu', 'Read'), L('Okunuyor', 'Reading')],
  list_dir: ['folder', L('Klasöre bakıldı', 'Listed'), L('Klasöre bakılıyor', 'Listing')],
  search: ['search', L('Arandı', 'Searched'), L('Aranıyor', 'Searching')],
  explore: ['explore', L('Araştırıldı', 'Explored'), L('Araştırılıyor', 'Exploring')],
  work: ['explore', L('İşçi ajan bitirdi', 'Helper finished'), L('İşçi ajan çalışıyor', 'Helper at work')],
  remember: ['check', L('Hafızaya yazıldı', 'Remembered'), L('Hafızaya yazılıyor', 'Remembering')],
  skill: ['book', L('Beceri okundu', 'Loaded the skill'), L('Beceri okunuyor', 'Loading the skill')],
  write_file: ['edit', L('Yazıldı', 'Wrote'), L('Yazılıyor', 'Writing')],
  edit_file: ['edit', L('Düzenlendi', 'Edited'), L('Düzenleniyor', 'Editing')],
  run_command: ['terminal', L('Çalıştırıldı', 'Ran'), L('Çalışıyor', 'Running')],
  update_plan: ['list', L('Plan güncellendi', 'Updated the plan'), L('Plan yapılıyor', 'Planning')],
  ask_user: ['help', L('Soruldu', 'Asked'), L('Yanıtını bekliyor', 'Waiting for your answer')],
  web_search: ['globe', L('İnternette arandı', 'Searched the web'), L('İnternette aranıyor', 'Searching the web')],
  web_fetch: ['globe', L('Sayfa okundu', 'Read the page'), L('Sayfa okunuyor', 'Reading the page')],
  browser_open: ['globe', L('Sayfa açıldı', 'Opened'), L('Sayfa açılıyor', 'Opening')],
  browser_read: ['globe', L('Sayfaya bakıldı', 'Looked at the page'), L('Sayfaya bakılıyor', 'Looking at the page')],
  browser_click: ['globe', L('Tıklandı', 'Clicked'), L('Tıklanıyor', 'Clicking')],
  browser_type: ['globe', L('Yazı girildi', 'Typed'), L('Yazı giriliyor', 'Typing')],
  browser_key: ['globe', L('Tuşa basıldı', 'Pressed'), L('Tuşa basılıyor', 'Pressing')],
  browser_scroll: ['globe', L('Kaydırıldı', 'Scrolled'), L('Kaydırılıyor', 'Scrolling')],
  browser_screenshot: ['image', L('Ekran görüntüsü alındı', 'Took a screenshot'), L('Ekran görüntüsü alınıyor', 'Taking a screenshot')],
  browser_eval: ['globe', L('Sayfada kod çalıştı', 'Ran code in the page'), L('Sayfada kod çalışıyor', 'Running code in the page')],
};

function toolText(name) {
  if (TOOLS[name]) return TOOLS[name];
  const own = name.replace(/^mcp__/, '').split('__').join(' / ');
  return ['plug', own, own];
}

function argsOf(call) {
  try {
    return JSON.parse(call.args || '{}');
  } catch {
    return {};
  }
}

/** What a call is about, in a few words. */
function subject(name, a) {
  if (a.path) return baseName(a.path) + (a.offset ? `:${a.offset}` : '');
  if (name === 'browser_click' && a.x != null && !a.ref) return `${a.x}, ${a.y}`;
  if (a.url) return a.url.replace(/^https?:\/\/(www\.)?/, '').replace(/\/$/, '');
  const text = a.command ?? a.pattern ?? a.query ?? a.task ?? a.question ?? a.key ?? (name === 'browser_type' ? a.text : name === 'skill' ? a.name : null);
  return text == null ? '' : String(text).split('\n')[0];
}

/** A whole conversation as text: what was said, and one line for each step. */
export function asMarkdown(t) {
  const out = ['# ' + (t.title || 'RCode')], failed = new Set(t.messages.filter(m => m.role === 'tool' && !m.ok).map(m => m.call));
  const step = c => `- ${toolText(c.name)[1]} \`${subject(c.name, argsOf(c)).replaceAll('`', "'")}\`${failed.has(c.id) ? L(' (olmadı)', ' (failed)') : ''}`.replace(' ``', '');
  for (const m of t.messages) {
    if (m.role === 'user' && !m.auto) out.push(`## ${L('Sen', 'You')}`, [m.text, ...(m.attached || []).map(a => `(${a})`)].filter(Boolean).join('\n'));
    else if (m.role === 'assistant') out.push(m.text.trim(), m.calls.filter(c => c.name !== 'update_plan').map(step).join('\n'));
    else if (m.role === 'note' || m.role === 'error') out.push('> ' + m.text.replaceAll('\n', '\n> '));
  }
  // The steps of several answers in a row are one list.
  return out.filter(Boolean).join('\n\n').replace(/(\n- .*)\n(?=\n- )/g, '$1') + '\n';
}

/** The conversation, the line at its end that says that work is going on, and what keeps the end in view. */
let root, label, follow;
/** The group of steps that is being added to. */
let work = null;
const rows = new Map();
/** What is arriving right now: the thought, the answer with the box around it, and a call being written. */
let live = {};
/** Set while an event is handled, in contrast to drawing a task that is being opened. */
let happening = false;

const put = node => label.before(node);

// ---------- groups of steps ----------

class Work {
  constructor() {
    this.count = {};
    this.items = 0;
    this.list = h('div.rows');
    this.head = h('span.cut');
    this.plus = this.minus = 0;
    this.delta = h('span.delta');
    const flip = () => (this.byHand = true, this.node.classList.toggle('open'));
    this.node = h('div.work.one.open',
      h('button.sum', { onclick: flip, hidden: true }, this.head, this.delta, icon('turn', 'turn')),
      h('div.fold', this.list));
    put(this.node);
  }

  add(row, kind) {
    this.items++;
    if (kind) this.count[kind] = (this.count[kind] || 0) + 1;
    this.head.textContent = this.summary();
    // The second step brings the title.
    if (this.items === 2) {
      this.node.classList.remove('one');
      $('.sum', this.node).hidden = false;
    }
    this.list.append(row);
    if (happening) rise(row, 6);
  }

  tally(add, del) {
    this.plus += add;
    this.minus += del || 0;
    this.delta.replaceChildren(h('span.plus', '+' + this.plus), this.minus ? h('span.minus', '−' + this.minus) : '');
  }

  picture(src) {
    this.shots ||= this.node.appendChild(h('div.shots'));
    this.shots.append(h('button', { onclick: () => zoom(src), 'aria-label': L('Büyüt', 'Enlarge') }, h('img', { src, alt: '', loading: 'lazy' })));
  }

  summary() {
    const c = this.count, out = [];
    const say = (n, tr, one, many) => n && out.push(L(`${n} ${tr}`, `${n} ${n === 1 ? one : many}`));
    say((c.read_file || 0), 'dosya okundu', 'file read', 'files read');
    say((c.search || 0) + (c.list_dir || 0) + (c.explore || 0), 'arama', 'search', 'searches');
    say((c.write_file || 0) + (c.edit_file || 0), 'düzenleme', 'edit', 'edits');
    say((c.run_command || 0), 'komut', 'command', 'commands');
    say(Object.keys(c).filter(k => /^(browser|web)_/.test(k)).reduce((n, k) => n + c[k], 0), 'tarayıcı adımı', 'browser step', 'browser steps');
    say(Object.keys(c).filter(k => k.startsWith('mcp__')).reduce((n, k) => n + c[k], 0), 'harici araç', 'external tool', 'external tools');
    if (!out.length) return L('Düşündü', 'Thought');
    return out.join(', ');
  }

  /** Folds the steps away once the work goes on elsewhere. */
  close() {
    if (this.items > 1 && !this.byHand) this.node.classList.remove('open');
  }
}

const group = () => (work ||= new Work());
function endGroup() {
  work?.close();
  work = null;
}

/** Line that opens to show more. `fill` builds the content when it is first needed. */
function foldRow(glyph, name, what, fillMore) {
  const end = h('span.end'), more = h('div.more'), title = h('b', name), target = h('span.what.cut', what);
  const node = h('div.row',
    h('button', {
      'aria-expanded': 'false',
      onclick: e => {
        const open = node.classList.toggle('open');
        e.currentTarget.setAttribute('aria-expanded', String(open));
        if (open) fillMore(more);
      },
    }, icon(glyph), title, target, end),
    h('div.fold', h('div', more)));
  return { node, end, more, title, target };
}

/** What a thought is about, in one line: the newest heading of a summary, or all of a short thought. */
const apart = text => text.replace(/\*\*\*\*/g, '**\n\n**');

function gist(raw) {
  const text = apart(raw);
  const heading = [...text.matchAll(/^\s*(?:#{1,4} +(.+)|\*\*(.+?)\*\*)\s*$/gm)].pop();
  const short = text.trim().length <= 120 && !text.trim().includes('\n') && text.trim();
  return (heading?.[1] || heading?.[2] || short || '').replace(/[*_`]/g, '').trim();
}

/** What the model thinks. Opened while it is still thinking, it can be read along. */
class Thought {
  constructor(text) {
    this.text = text || '';
    Object.assign(this, foldRow('brain', text ? L('Düşündü', 'Thought') : L('Düşünüyor', 'Thinking'), '', () => this.draw()));
    this.begun = text ? 0 : Date.now();
    this.title.classList.add('cut');
    this.name(text ? L('Düşündü', 'Thought') : L('Düşünüyor', 'Thinking'));
    group().add(this.node);
  }

  name(otherwise) {
    this.title.textContent = gist(this.text) || otherwise;
  }

  push(piece) {
    this.text += piece;
    this.timer ||= setTimeout(() => this.draw(), 150);
  }

  finish(text = this.text) {
    this.text = text;
    this.name(L('Düşündü', 'Thought'));
    this.end.textContent = '';
    this.begun = 0;
    this.draw();
  }

  draw() {
    clearTimeout(this.timer);
    this.timer = 0;
    this.name(this.begun ? L('Düşünüyor', 'Thinking') : L('Düşündü', 'Thought'));
    if (this.node.classList.contains('open')) this.more.replaceChildren(h('div.md', { html: markdown(apart(this.text)) }));
  }
}

/** A call whose arguments are still arriving. A long file takes a while, so its lines are counted. */
class Draft {
  constructor(name) {
    this.verb = toolText(name)[2];
    this.counts = name === 'write_file';
    this.head = '';
    this.lines = 0;
  }

  push(piece) {
    for (const c of this.counts ? piece : '') {
      if (this.slash && c === 'n') this.lines++;
      this.slash = !this.slash && c === '\\';
    }
    if (this.path != null || this.head.length > 2000) return;
    this.head += piece;
    const path = this.head.match(/"path"\s*:\s*("(?:[^"\\]|\\.)*")/);
    if (path) this.path = baseName(JSON.parse(path[1]));
  }
}

class Step {
  /** `at` is set if the call was made before the task was opened. */
  constructor(call, at) {
    this.args = argsOf(call);
    this.name = call.name;
    this.output = '';
    const [glyph, , doing] = toolText(call.name);
    Object.assign(this, foldRow(glyph, doing, subject(call.name, this.args), more => this.draw(more)));
    if (/command|pattern/.test(Object.keys(this.args)[0] || '') || this.args.command) this.target.classList.add('mono');
    this.target.title = String(this.args.path || this.args.command || this.args.url || '');
    this.begun = at;
    this.end.append(this.clock = h('span.num'), h('i.spin'));
    group().add(this.node, call.name);
    this.home = work;
    rows.set(call.id, this);
  }

  /** Output of a running command. */
  feed(chunk) {
    this.output = (this.output + chunk).slice(-20_000);
    if (!this.node.classList.contains('open') || this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      if (!this.done) this.draw(this.more);
    });
  }

  /** A call that waits for the user says so, instead of looking busy. */
  ask(on) {
    this.node.classList.toggle('asking', on);
    this.title.textContent = !on ? toolText(this.name)[2] : this.name === 'ask_user' ? L('Yanıt bekliyor', 'Waiting for an answer') : L('Onay bekliyor', 'Waiting for approval');
  }

  finish(m) {
    this.done = m;
    this.node.classList.remove('asking');
    const x = m.meta || {}, [, past] = toolText(this.name);
    if (x.add != null) this.home.tally(x.add, x.del);
    const denied = x.denied, stopped = x.stopped;
    const failed = !m.ok && !denied && !stopped;
    this.title.textContent = denied ? L('İzin verilmedi', 'Not allowed') : stopped ? L('Durduruldu', 'Stopped') : past;
    if (x.on) this.target.textContent = x.on;
    this.node.classList.toggle('bad', failed);
    const facts = [
      x.add != null && h('span', h('span.plus', '+' + x.add), ' ', x.del ? h('span.minus', '−' + x.del) : ''),
      x.exit > 0 ? L(`kod ${x.exit}`, `exit ${x.exit}`) : x.state === 'timeout' ? L('süre doldu', 'timed out') : failed && L('olmadı', 'failed'),
      x.state === 'background' && L('arka planda', 'in the background'),
      x.reads && L(`${x.reads} adım`, `${x.reads} steps`),
      duration(m.ms),
    ].filter(Boolean);
    this.end.replaceChildren(...facts.flatMap((f, i) => (i ? [h('span', '·'), f] : [f])));
    if (m.ok && x.path) forgetFiles();
    if (m.image) this.home.picture(picture(S.open, 'image/' + encodeURIComponent(m.call)));
    if (this.node.classList.contains('open')) this.draw(this.more);
  }

  draw(more) {
    const m = this.done, a = this.args;
    const text = m ? m.content.replace(/^exit code \S+\n/, '') : this.output;
    const parts = [];
    if (this.name === 'run_command') {
      // Output that is still coming in stays at its end, unless someone scrolled up in it.
      const old = more.firstChild, end = !old || old.scrollHeight - old.scrollTop - old.clientHeight < 30, top = old?.scrollTop;
      const pre = h('pre', h('span.f', '$ '), a.command || '', '\n', text);
      more.replaceChildren(pre);
      pre.scrollTop = end && !m ? pre.scrollHeight : top || 0;
      return;
    }
    if (m?.meta?.diff) parts.push(h('div.diff', { html: diffRows(m.meta.diff) }), h('button', { onclick: () => emit('file', a.path) }, L('Dosyayı aç', 'Open the file')));
    else if (this.name === 'explore' || this.name === 'work') parts.push(m ? h('div.md', { html: markdown(m.content) }) : h('pre', text || '…'));
    else if (this.name === 'ask_user') parts.push(h('div.md', h('p', h('strong', a.question)), h('p', m?.content || '')));
    else parts.push(h('pre', text || '…'));
    more.replaceChildren(...parts);
  }
}

// ---------- messages ----------

function addUser(m, i) {
  endGroup();
  if (m.auto) return addAuto(m);
  const command = m.cmd && m.text.match(/^(\/\S+)([\s\S]*)$/);
  put(h('div.me', { 'data-at': m.at },
    m.images?.map(src => h('img', { src, alt: '' })),
    m.text && h('div.bubble', command ? [h('b', command[1]), command[2]] : m.text),
    m.attached?.length > 0 && h('div.with', m.attached.map(a => h('span', a))),
    h('div.acts',
      iconButton('copy', L('Kopyala', 'Copy'), e => copyText(m.text, e.currentTarget), { class: 'tiny' }),
      iconButton('undo', L('Bu mesaja dön', 'Go back to this message'), e => rewindMenu(e.currentTarget, m), { class: 'tiny' }))));
}

/** Messages RCode wrote itself: a failed check, or a goal that is not reached yet. */
function addAuto(m) {
  const failed = m.cmd === 'check';
  const [first, ...rest] = m.text.split('\n');
  const name = failed ? first.match(/`(.+)`/)?.[1] : '';
  const r = foldRow(failed ? 'warn' : 'target', failed ? L('Geçmedi, düzeltiliyor:', 'Failed, fixing:') : L('Hedefe devam:', 'Goal not reached:'), failed ? name : first.replace('The goal is not reached yet. ', ''), more => more.replaceChildren(h('pre', rest.join('\n').trim())));
  if (failed) r.target.classList.add('mono');
  put(h('div.work.one', r.node));
}

function addAssistant(m) {
  const { thought, stream, box } = live;
  live = {};
  if (m.think) thought ? thought.finish(m.think) : new Thought(m.think);
  else thought?.finish();
  if (m.text.trim()) {
    endGroup();
    // The answer that was written out while it arrived simply stays.
    const said = stream ? box : h('div.said', h('div.md', { html: markdown(m.text) }));
    if (stream) stream.finish(m.text);
    else put(said);
    if (!m.calls.length) said.append(h('div.acts', iconButton('copy', L('Kopyala', 'Copy'), e => copyText(m.text, e.currentTarget), { class: 'tiny' })));
  } else box?.remove();
  // The plan has its place above the composer.
  for (const c of m.calls) if (c.name !== 'update_plan') new Step(c, happening ? 0 : m.at);
}

function addNote(m, last) {
  // Right after the user's message it says what a command picked, such as the branch.
  const info = m.ok && last?.role === 'user' && !last.auto;
  if (!info) endGroup();
  put(h('div.note', { class: info ? 'info' : m.ok ? 'good' : 'warn' }, icon(m.ok ? 'check' : 'warn'), h('span', m.text)));
}

function addError(m) {
  endGroup();
  const again = guard(() => send(S.open, { text: L('devam', 'continue') }));
  put(h('div.fault', icon('warn'), h('span.grow', m.text), h('button.btn.small', { onclick: again }, L('Sürdür', 'Continue'))));
}

function add(m, i) {
  if (m.role === 'user') addUser(m, i);
  else if (m.role === 'assistant') addAssistant(m);
  else if (m.role === 'tool') rows.get(m.call)?.finish(m);
  else if (m.role === 'note') addNote(m, S.task.messages[i - 1]);
  else if (m.role === 'error') addError(m);
  else if (m.role === 'summary') {
    endGroup();
    const text = m.text.replace(/^Summary of the work so far:\n/, '').replace(/\n\n<[\s\S]*$/, '');
    put(h('div.line', h('button', { onclick: () => sheet({ title: L('Özet', 'Summary'), width: 680, body: h('div.md', { html: markdown(text) }), actions: [[L('Kapat', 'Close'), 'main']] }) }, L('Konuşma özetlendi', 'The conversation was summarised'))));
  }
}

/** After /plan: one click carries the plan out. */
function addPlanButton() {
  const last = S.task.messages.findLast(m => m.role === 'user' && !m.auto);
  if (last?.cmd !== 'plan' || S.task.messages.at(-1)?.role !== 'assistant') return;
  const go = mode => guard(async () => {
    if (mode) await api('/sessions/' + S.open, { mode }, 'PATCH');
    await send(S.open, { text: L('Planı uygula', 'Carry out the plan') });
  });
  const inPlan = S.tasks.get(S.open).mode === 'plan';
  put(h('div.plan-go', h('button.btn.main', { onclick: go(inPlan ? 'safe' : null) }, L('Planı uygula', 'Carry out the plan')), h('span.faint', L('veya değiştirmek istediğini yaz', 'or write what to change'))));
}

export function zoom(src) {
  overlay(h('div.zoom', { onclick: e => e.currentTarget.closest('.veil').dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })) }, h('img', { src, alt: '' })));
}

// ---------- going back ----------

async function rewind(m, files, force = false) {
  const r = await api(`/sessions/${S.open}/rewind`, { at: m.at, files, force });
  if (r.conflicts.length) {
    const text = L(`Bu dosyalar RCode’dan sonra da değişmiş, o değişiklikler kaybolur: ${r.conflicts.join(', ')}`, `These files were changed again after RCode, and those changes would be lost: ${r.conflicts.join(', ')}`);
    if (await confirm(L('Yine de geri alınsın mı?', 'Go back anyway?'), text, L('Geri al', 'Go back'), 'bad')) await rewind(m, files, true);
    return;
  }
  await openTask(S.open);
  fill(m.text, m.images || []);
}

const rewindMenu = (anchor, m) => menu(anchor, [
  { icon: 'undo', label: L('Konuşma ve dosyalar', 'Conversation and files'), about: L('Bu mesajdan sonraki dosya değişiklikleri geri alınır', 'Undoes file changes made after this message'), run: () => rewind(m, true) },
  { icon: 'edit', label: L('Yalnızca konuşma', 'Conversation only'), about: L('Dosyalar olduğu gibi kalır', 'Files stay as they are'), run: () => rewind(m, false) },
], { right: true });

/** For /undo: pick the message to go back to. */
on('rewind', () => {
  const mine = S.task.messages.filter(m => m.role === 'user' && !m.auto).reverse();
  if (!mine.length) return;
  let at = mine[0], files = true;
  const list = h('div.picks', mine.slice(0, 30).map((m, i) => h('label.item', h('input', { type: 'radio', name: 'at', checked: !i, onchange: () => (at = m) }), h('span.cut', m.text || L('görüntü', 'picture')))));
  const keep = h('label.item', h('input', { type: 'checkbox', checked: true, onchange: e => (files = e.target.checked) }), L('Dosya değişikliklerini de geri al', 'Undo the file changes too'));
  sheet({
    title: L('Hangi mesaja dönülsün?', 'Go back to which message?'), width: 560, body: [list, keep],
    actions: [cancel(), [L('Geri dön', 'Go back'), 'main', () => rewind(at, files)]],
  });
});

// ---------- what is happening right now ----------

const WORKING = L('Çalışıyor', 'Working');
let doing, clock;

/** Says at the end of the conversation what is going on; without a text the line disappears. */
function say(text) {
  label.classList.toggle('off', !text);
  if (text) doing.textContent = text;
  tick();
}

/** Called every second while the task runs: what takes long says how long, so that it does not seem stuck. */
export function tick() {
  if (!root || !S.task) return;
  const show = (node, since) => {
    const s = since ? Math.floor((Date.now() - since) / 1000) : 0;
    node.textContent = s < 3 ? '' : duration(s * 1000);
  };
  if (live.thought) show(live.thought.end, live.thought.begun);
  for (const r of rows.values()) if (!r.done) show(r.clock, r.begun);
  if (live.draft?.lines) clock.textContent = L(`${live.draft.lines + 1} satır`, `${live.draft.lines + 1} lines`);
  else show(clock, S.task.messages.findLast(m => m.role === 'user' && !m.auto)?.at);
}

/** A piece of the answer, of a thought, or of a call. */
function delta(e) {
  if (e.k === 'think') {
    (live.thought ||= new Thought()).push(e.v);
    return say(WORKING);
  }
  if (live.thought?.begun) live.thought.finish();
  if (e.k === 'tool') {
    live.draft = new Draft(e.v);
    return say(live.draft.verb);
  }
  if (e.k === 'args') {
    const d = live.draft;
    if (!d) return;
    d.push(e.v);
    return say([d.verb, d.path].filter(Boolean).join(' '));
  }
  if (!live.stream) {
    // The steps before an answer fold away as it begins.
    work?.close();
    live.stream = new Stream();
    put(live.box = h('div.said', live.stream.node));
  }
  live.stream.push(e.v);
  say(WORKING);
}

/** Removes a half answer that nothing will come of. */
function dropLive() {
  live.box?.remove();
  live.thought?.finish();
  live = {};
}

const EVENTS = {
  delta,
  msg({ msg: m }) {
    const i = S.task.messages.push(m) - 1;
    if (m.role === 'user' && !m.auto) {
      follow.end();
      rise([...document.querySelectorAll('.thread .me')].pop(), 16);
    }
    if (m.role !== 'tool' && m.role !== 'assistant') dropLive();
    add(m, i);
    if (S.tasks.get(S.open)?.running) say(WORKING);
    if (m.role === 'tool' && /write|edit|command/.test(m.name)) emit('files');
  },
  tool(e) {
    const r = rows.get(e.call);
    if (r) r.begun = Date.now();
  },
  cmd: e => rows.get(e.call)?.feed(e.chunk),
  status: e => say(e.v),
  // The service is busy, or its answer broke off and is asked for again.
  wait(e) {
    dropLive();
    say(e.v || WORKING);
  },
  // The card above the composer says the rest.
  waiting: () => say(''),
  end(e) {
    dropLive();
    say('');
    for (const r of rows.values()) if (!r.done) r.finish({ ok: false, content: '', meta: { stopped: true }, ms: 0 });
    endGroup();
    if (!e.stopped) addPlanButton();
  },
};

export function markAsking() {
  const asked = new Set(S.task?.approvals.map(c => c.id));
  for (const [id, r] of rows) if (!r.done) r.ask(asked.has(id));
}

/** Handles an event about the open task. */
export function threadEvent(e) {
  if (!root || !S.task || !EVENTS[e.t]) return;
  happening = true;
  try {
    EVENTS[e.t](e);
  } finally {
    happening = false;
  }
}

// ---------- drawing everything ----------

/** Whether the newest message is in view, or about to be. */
export const threadAtEnd = () => !follow || follow.on || follow.left < 90;
export const toEnd = at_once => follow?.end(at_once);
export const settle = () => follow?.settle();

/** Creates the empty conversation. `onscroll` is called whenever it moves or grows. */
export function createThread(canvas, onscroll) {
  label = h('div.live.off', h('span', h('i.spin'), doing = h('span.cut'), clock = h('span.num')));
  root = h('div.thread', label);
  follow = new Follow(canvas, root, onscroll);
  // Whoever opens a step wants to read it where it is.
  root.addEventListener('click', e => e.target.closest('.sum, .row > button') && follow.pause(), true);
  root.onclick = e => {
    const copy = e.target.closest('[data-copy]'), path = e.target.closest('[data-path]');
    if (copy) copyText($('pre', copy.closest('.code')).textContent, copy);
    if (path) emit('file', path.dataset.path);
  };
  return root;
}

/** Draws the messages from `from` on. Long conversations start with their last part. */
export function drawThread(from) {
  const all = S.task.messages;
  if (from == null) {
    from = Math.max(0, all.length - 120);
    while (from > 0 && !(all[from].role === 'user' && !all[from].auto)) from--;
  }
  root.replaceChildren(label);
  rows.clear();
  work = null;
  live = {};
  if (from > 0) put(h('div.line', h('button', { onclick: () => drawThread(0) }, L('Önceki mesajları göster', 'Show earlier messages'))));
  all.slice(from).forEach((m, i) => add(m, from + i));
  say(S.task.running && !S.task.waiting ? WORKING : '');
  if (S.task.running) return;
  endGroup();
  addPlanButton();
}
