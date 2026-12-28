// The panel on the right. Every tab is a module with an icon, a label and `draw`.
import { $, glide, h, icon, iconButton, later, rise, slide, travel } from './dom.js';
import { guard } from './dialogs.js';
import { L } from './i18n.js';
import { emit, on, S } from './state.js';
import { movers } from './sidebar.js';
import changes from './changes.js';
import git from './git.js';
import files from './files.js';
import terminal from './terminal.js';
import preview, { replaceable, worth } from './preview.js';
import browser from './browser.js';

const TABS = { changes, preview, files, git, terminal, browser };
const MOD = navigator.platform.startsWith('Mac') ? '⌘' : 'Ctrl ';
let shown = false, tab = 'changes', body;
/** Bodies of tabs that keep running while another one is on top. */
const kept = new Map();
/** Tasks whose page was already shown once; the panel does not open itself a second time. */
const presented = new Set();

const root = () => $('#panel');
export const visible = name => shown && !!S.task && tab === name;
/** The agent's browser has nothing to show before it was used. */
const offered = () => Object.entries(TABS).filter(([k]) => k !== 'browser' || S.task?.shot);

function tabButtons() {
  const buttons = offered().map(([k, t]) => h('button', {
    role: 'tab', 'aria-selected': String(k === tab), title: t.label, 'data-tab': k,
    onclick: () => openPanel(k),
  }, icon(t.icon), h('span', h('span', t.label))));
  return h('div.tabs', { role: 'tablist' }, buttons, h('span.grow'), iconButton('close', L('Paneli kapat', 'Close the panel') + ` (${MOD}J)`, togglePanel));
}

/** Draws the open tab. `options` say what to show in it, such as a file. */
const draw = guard(async options => {
  if (!shown || !S.task) return;
  await TABS[tab].draw(body, options || {});
});

function openPanel(name = tab, options) {
  if (!S.open) return;
  const fresh = !shown || name !== tab;
  tab = name;
  const closed = !shown;
  if (closed) {
    shown = true;
    glide(movers(), () => {
      document.body.classList.add('panel');
      root().hidden = false;
    });
    slide(root(), root().offsetWidth);
  }
  if (fresh || !body) {
    drawTabs();
    // The page in the preview keeps its state behind the other tabs.
    if (body && [...kept.values()].includes(body)) body.hidden = true;
    else body?.remove();
    body = kept.get(tab) || h('div.pbody', { class: 'p-' + tab });
    body.hidden = false;
    if (TABS[tab].stays) kept.set(tab, body);
    if (!body.isConnected) root().append(body);
    width();
    if (!closed) rise(body, 8);
    emit('dock');
  }
  draw(options);
}

function drawTabs() {
  const old = $('.tabs', root()), now = tabButtons(), tabs = e => [...e.querySelectorAll('[role=tab]')];
  if (!old) return root().append(now);
  const places = new Map(tabs(old).map(e => [e.dataset.tab, e.getBoundingClientRect()]));
  old.replaceWith(now);
  for (const e of tabs(now)) travel(e, places.get(e.dataset.tab), { ms: 340 });
}

/** Ends what still runs behind the tabs. */
function release() {
  for (const [k, b] of kept) {
    TABS[k].close();
    b.remove();
  }
  if ([...kept.values()].includes(body)) body = null;
  kept.clear();
}

export function togglePanel() {
  if (!shown) return openPanel();
  shown = false;
  presented.add(S.open);
  emit('dock');
  const p = root(), w = p.offsetWidth;
  glide(movers(), () => {
    document.body.classList.remove('panel');
    p.classList.add('leaving');
  });
  slide(p, w, true).then(() => {
    p.classList.remove('leaving');
    p.hidden = !shown;
    if (!shown) release();
  });
}

/** Buttons in the header while the panel is closed. */
export const panelButtons = () =>
  h('div.tools', offered().map(([k, t]) => iconButton(t.icon, t.label, () => openPanel(k), { 'data-tab': k })));

// ---------- width ----------

/** A page needs more room than a list, so its tab remembers a width of its own. */
const store = () => (TABS[tab].wide ? 'wide' : 'panel');

function width(w = +localStorage[store()] || (TABS[tab].wide ? innerWidth * 0.46 : 440)) {
  const most = Math.max(340, TABS[tab].wide ? innerWidth - 640 : Math.min(900, innerWidth - 420));
  const now = Math.round(Math.max(340, Math.min(most, w)));
  document.documentElement.style.setProperty('--panel', now + 'px');
  return now;
}

function resizable() {
  let now = width();
  const grip = h('div.grip', {
    onpointerdown: e => {
      grip.setPointerCapture(e.pointerId);
      document.body.classList.add('dragging');
      grip.onpointermove = e => {
        now = width(innerWidth - e.clientX);
      };
    },
    onpointerup: () => {
      grip.onpointermove = null;
      document.body.classList.remove('dragging');
      localStorage[store()] = now;
    },
  });
  root().append(grip);
}

/** Opens the panel by itself, once per task and only if there is room for it. */
function present(name, options) {
  if (shown || !S.task || presented.has(S.open) || innerWidth <= 1180) return;
  presented.add(S.open);
  openPanel(name, options);
}

export function startPanel() {
  resizable();
  const again = later(250, () => ['changes', 'git', 'files'].includes(tab) && draw({ again: true }));
  on('open', () => {
    // The panel belongs to a task; the home screen has none.
    if (S.open) return;
    shown = false;
    document.body.classList.remove('panel');
    root().hidden = true;
    release();
  });
  on('task', () => {
    if (!shown) return;
    if (tab === 'browser' && !S.task.shot) return openPanel('changes');
    drawTabs();
    draw();
  });
  on('files', again);
  on('files', later(700, () => preview.changed()));
  on('git', again);
  on('panel', o => openPanel(o.tab, o));
  on('file', path => openPanel('files', { path }));
  on('shell', o => openPanel('terminal', o));
  on('term', e => terminal.event(e, visible('terminal') && body));
  on('shot', e => {
    if (e.sid !== S.open || !S.task) return;
    const first = !S.task.shot;
    S.task.shot = e.shot;
    if (first) {
      emit('tools');
      if (shown) drawTabs();
    }
    if (visible('browser')) return draw({ again: true });
    present('browser');
    presented.add(e.sid);
  });
  // The first page of a task opens by itself. The one of its server takes over as soon as it answers.
  const page = later(400, guard(async () => {
    const id = S.open, may = () => S.task && S.open === id && (shown ? visible('preview') && replaceable() : !presented.has(id));
    const what = may() && (await worth());
    if (!what || !may()) return;
    if (shown) draw({ what, byItself: true });
    else present('preview', { what, byItself: true });
  }));
  on('files', page);
  on('servers', page);
}
