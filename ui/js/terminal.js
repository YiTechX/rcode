// Tab with a terminal for the user's own commands. They run with the user's rights, not the agent's.
import { api } from './api.js';
import { $, baseName, h, iconButton } from './dom.js';
import { guard, toast } from './dialogs.js';
import { L } from './i18n.js';
import { S } from './state.js';
import { attach } from './composer.js';
import { escape } from './markdown.js';

const LIMIT = 200_000;
/** Per task: the output so far, the folder, and the commands typed. */
const state = new Map();
const get = id => state.get(id) || state.set(id, { text: '', cwd: '', history: [], running: false, last: null, attach: false }).get(id);

// ---------- output ----------

const COLOURS = ['faint', 'minus', 'plus', 'c-n', 'c-f', 'c-k', 'c-f', ''];

/** Turns terminal codes into spans. Codes that move the cursor are dropped. */
function ansi(text) {
  let open = false, bold = false, colour = '';
  const style = codes => {
    for (let i = 0; i < codes.length; i++) {
      const c = codes[i];
      if (c === 0) [bold, colour] = [false, ''];
      else if (c === 1) bold = true;
      else if (c === 2) colour = 'faint';
      else if (c === 22) bold = false;
      else if (c === 39) colour = '';
      else if (c >= 30 && c <= 37) colour = COLOURS[c - 30];
      else if (c >= 90 && c <= 97) colour = COLOURS[c - 90];
      // Colours from a palette are followed by their own numbers.
      else if (c === 38 || c === 48) i += codes[i + 1] === 5 ? 2 : 4;
    }
    const cls = [bold && 'bold', colour].filter(Boolean).join(' ');
    const out = (open ? '</span>' : '') + (cls ? `<span class="${cls}">` : '');
    open = !!cls;
    return out;
  };
  // A carriage return starts the line again, as progress bars do.
  const lines = text.replace(/\r+\n/g, '\n').split('\n').map(l => l.slice(l.lastIndexOf('\r', l.length - 2) + 1));
  const html = escape(lines.join('\n'))
    .replace(/\x1b\][^\x07\x1b]*(\x07|\x1b\\)/g, '')
    .replace(/\x1b\[([\d;]*)m/g, (_, c) => style(c.split(';').map(Number)))
    .replace(/\x1b\[[\d;?]*[A-Za-z]|\x1b[=>()][\dAB]?|[\x00-\x08\x0b-\x1f]/g, '');
  return html + (open ? '</span>' : '');
}

function write(t, text) {
  t.text = (t.text + text).slice(-LIMIT);
  if (t.last) t.last.out = (t.last.out + text).slice(-40_000);
}

function paint(root, t) {
  const out = $('.screen', root);
  if (!out) return;
  const end = root.scrollHeight - root.scrollTop - root.clientHeight < 40;
  out.innerHTML = ansi(t.text);
  if (end) root.scrollTop = root.scrollHeight;
}

// ---------- commands ----------

async function run(root, cmd, andAttach) {
  const id = S.open, t = get(id);
  if (!cmd) return;
  if (cmd === 'clear' || cmd === 'cls') {
    t.text = '';
    return paint(root, t);
  }
  if (t.history.at(-1) !== cmd) t.history.push(cmd);
  t.last = null;
  write(t, `\x1b[1m\x1b[94m${prompt(t)}\x1b[0m\x1b[1m ${cmd}\x1b[0m\n`);
  paint(root, t);
  root.scrollTop = root.scrollHeight;
  try {
    const r = await api(`/sessions/${id}/terminal`, { cmd, cwd: t.cwd });
    t.cwd = r.cwd;
    t.running = !!r.running;
    t.last = r.running ? { cmd, out: '' } : null;
    t.attach = andAttach && t.running;
  } catch (e) {
    write(t, `\x1b[31m${e.message}\x1b[0m\n`);
  }
  if (S.open === id && root.isConnected) draw(root);
}

const prompt = t => (t.cwd && t.cwd !== S.task.workspace ? baseName(t.cwd) : baseName(S.task.workspace)) + ' $';

function attachLast(t) {
  // Codes for colour mean nothing to the model.
  const out = ansi(t.last.out).replace(/<[^>]+>/g, '').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&amp;/g, '&');
  attach('$ ' + t.last.cmd, `I ran \`${t.last.cmd}\` (exit code ${t.last.code ?? 'none'}):\n${out.trim() || '(no output)'}`);
}

function draw(root) {
  const t = get(S.open);
  const input = h('input', { 'aria-label': L('Komut', 'Command'), spellcheck: 'false', autocomplete: 'off', placeholder: t.running ? L('Çalışıyor', 'Running') : '', disabled: t.running });
  let at = t.history.length;
  input.onkeydown = e => {
    if (e.key === 'Enter') {
      const cmd = input.value.trim();
      input.value = '';
      guard(run)(root, cmd);
    } else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      at = Math.max(0, Math.min(t.history.length, at + (e.key === 'ArrowUp' ? -1 : 1)));
      input.value = t.history[at] || '';
    }
  };
  const stop = guard(() => api(`/sessions/${S.open}/terminal`, null, 'DELETE'));
  root.replaceChildren(
    h('pre.screen'),
    h('div.ask', h('span', prompt(t)), input,
      t.running ? h('button.btn.small', { onclick: stop }, L('Durdur', 'Stop')) : t.last && iconButton('plus', L('Son çıktıyı mesaja ekle', 'Add the last output to the message'), () => attachLast(t))));
  if (!t.text) $('.screen', root).append(h('span.faint', L('Buradaki komutları sen çalıştırırsın, senin yetkinle. Yazma alanında ! ile başlayan komutlar da burada çalışır.', 'Commands here are yours and run with your rights. Commands typed after ! in the message box run here too.')));
  else paint(root, t);
  root.scrollTop = root.scrollHeight;
  root.onclick = e => {
    if (!getSelection().toString() && !e.target.closest('button')) input.focus({ focusVisible: false });
  };
  if (!t.running) input.focus({ focusVisible: false });
}

export default {
  icon: 'terminal',
  label: 'Terminal',
  async draw(root, { cmd, attach }) {
    draw(root);
    if (!cmd) return;
    if (get(S.open).running) return toast(L('Önceki komut hâlâ çalışıyor', 'The previous command is still running'));
    await run(root, cmd, attach);
  },
  /** Output of a running command; `root` is given while the tab is visible. */
  event(e, root) {
    const t = get(e.sid);
    if (e.chunk) write(t, e.chunk);
    if (e.end) {
      t.running = false;
      if (t.last) t.last.code = e.code;
      if (t.text && !t.text.endsWith('\n')) t.text += '\n';
      if (e.code) t.text += `\x1b[31m${L('çıkış kodu', 'exit code')} ${e.code}\x1b[0m\n`;
      if (t.attach && t.last && S.open === e.sid) attachLast(t);
      t.attach = false;
    }
    if (!root || e.sid !== S.open) return;
    e.end ? draw(root) : paint(root, t);
  },
};
