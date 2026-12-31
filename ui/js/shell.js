// Puts the window together: header, canvas, composer, shortcuts, and events from the server.
import { api, listen, openLink } from './api.js';
import { $, baseName, h, icon, iconButton, rise, travel } from './dom.js';
import { guard, toast } from './dialogs.js';
import { L } from './i18n.js';
import { current, emit, home, on, openTask, S, send } from './state.js';
import { allowFirst, createComposer, drawCards, fill, focusComposer, stop } from './composer.js';
import { createThread, drawThread, markAsking, settle, threadAtEnd, threadEvent, tick, toEnd } from './thread.js';
import { newTask, startSidebar, taskMenu, toggleSidebar } from './sidebar.js';
import { drawHome } from './home.js';
import { drawPills } from './pills.js';
import { panelButtons, startPanel, togglePanel } from './panel.js';
import { openPalette } from './palette.js';
import { openSettings } from './settings.js';

const MOD = navigator.platform.startsWith('Mac') ? '⌘' : 'Ctrl ';
let canvas, dock, title;

// ---------- page ----------

function drawTitle() {
  const t = current(), folder = baseName(home(t));
  title.replaceChildren(icon('folder'), h('span.cut', { title: t.workspace }, t.origin ? `${folder} · ${t.branch}` : folder), h('b.cut', { title: t.title }, t.title || L('Yeni görev', 'New task')));
}

function draw() {
  const main = $('#main'), t = current(), box = $('.comp', main)?.getBoundingClientRect(), wasHome = !!$('.home', main);
  // The message box is the same one on every page, so it moves over instead of appearing anew.
  const moveBox = () => box && wasHome === !!t && travel($('.comp', main), box, { ms: 620 });
  canvas = h('div.canvas');
  dock = null;
  // Only shown while the side bar, which has the same buttons, is hidden.
  const opener = [iconButton('side', L('Kenar çubuğu', 'Side bar') + ` (${MOD}B)`, toggleSidebar, { class: 'opener' }), iconButton('edit', L('Yeni görev', 'New task') + ` (${MOD}N)`, () => newTask(), { class: 'opener' })];
  if (!t) {
    main.replaceChildren(h('div.top.bare', opener), canvas);
    drawHome(canvas);
    return moveBox();
  }
  dock = h('div.dock', h('div', createComposer()));
  const options = e => taskMenu(e.currentTarget, current());
  main.replaceChildren(h('div.top', opener, title = h('div.title'), iconButton('more', L('Seçenekler', 'Options'), options), h('span.grow'), panelButtons()), canvas, dock);
  canvas.append(createThread(canvas, jump));
  // The scroll bar takes some of the width of the conversation. The composer leaves out as much.
  dock.style.setProperty('--bar', (canvas.offsetWidth - canvas.clientWidth) / 2 + 'px');
  drawTitle();
  moveBox();
}

/** Everything above the composer. It takes its room from the conversation. */
function drawDock() {
  markAsking();
  drawCards(dock.firstChild);
  drawPills(dock.firstChild);
  settle();
}

/** Button that leads back to the newest message. */
function jump() {
  if (!dock) return;
  const old = $('.jump', dock);
  if (threadAtEnd()) return old?.remove();
  if (!old) dock.firstChild.append(h('button.jump', { onclick: () => toEnd(), 'aria-label': L('En alta in', 'Jump to the end') }, icon('down')));
}

// ---------- events ----------

function notify(t, text) {
  if (!document.hidden && S.open === t.id) return;
  if (S.cfg.sound) chime();
  if (S.cfg.notify && document.hidden && Notification.permission === 'granted') {
    const n = new Notification(t.title || 'RCode', { body: text, icon: '/icon.png', tag: t.id });
    n.onclick = () => {
      window.focus();
      guard(openTask)(t.id);
    };
  }
  if (document.hidden) document.title = `${text}: ${t.title}`;
}

/** Two soft notes; no sound file needed. */
function chime() {
  const a = new AudioContext(), out = a.createGain();
  out.connect(a.destination);
  out.gain.setValueAtTime(0, a.currentTime);
  out.gain.linearRampToValueAtTime(0.07, a.currentTime + 0.02);
  out.gain.exponentialRampToValueAtTime(0.0001, a.currentTime + 0.9);
  [[659, 0], [988, 0.12]].forEach(([f, at]) => {
    const o = a.createOscillator();
    o.frequency.value = f;
    o.connect(out);
    o.start(a.currentTime + at);
    o.stop(a.currentTime + 0.9);
  });
  setTimeout(() => a.close(), 1200);
}

function onEvent(e) {
  const mine = e.sid === S.open;
  if (e.t === 'resync') return resync();
  if (e.t === 'notice') return toast(e.v);
  if (e.t === 'config') {
    S.cfg = e.config;
    return emit('config');
  }
  if (e.t === 'meta') {
    const t = e.session, before = S.tasks.get(t.id);
    S.tasks.set(t.id, t);
    if (t.waiting && !before?.waiting) notify(t, L('Onayını bekliyor', 'Waiting for you'));
    emit('tasks');
    if (t.id === S.open) {
      drawTitle();
      drawDock();
      if (before?.changes !== t.changes) emit('files');
      if (before && JSON.stringify(before.bg) !== JSON.stringify(t.bg)) emit('servers');
    }
    return;
  }
  if (e.t === 'gone') {
    S.tasks.delete(e.sid);
    emit('tasks');
    return mine && openTask(null);
  }
  if (e.t === 'approval' && mine) {
    S.task.approvals.push(e.card);
    drawDock();
    threadEvent({ t: 'waiting' });
  }
  if (e.t === 'approved' && mine) {
    S.task.approvals = S.task.approvals.filter(c => c.id !== e.id);
    drawDock();
  }
  if (e.t === 'end') ended(e);
  if (e.t === 'term' || e.t === 'shot') return emit(e.t, e);
  if (mine) threadEvent(e);
}

const ended = guard(async e => {
  const t = S.tasks.get(e.sid);
  if (!t) return;
  // A stopped task has nothing to ask any more.
  if (e.sid === S.open && S.task) {
    S.task.approvals = [];
    drawDock();
  }
  if (e.sid !== S.open || document.hidden) S.unseen.add(e.sid);
  if (!e.stopped) notify(t, L('Bitti', 'Finished'));
  emit('tasks');
  const next = S.queue.get(e.sid);
  if (!next) return;
  S.queue.delete(e.sid);
  // After a stop the waiting message goes back to the composer instead of starting the next run.
  if (e.stopped) {
    if (e.sid === S.open) fill(next.text, next.images);
    else S.drafts.set(e.sid, { images: [], attachments: [], ...next });
  } else await send(e.sid, next);
  if (e.sid === S.open) drawDock();
});

const resync = guard(async () => {
  const info = await api('/state');
  Object.assign(S, { info, cfg: info.config, tasks: new Map(info.sessions.map(t => [t.id, t])) });
  emit('tasks');
  if (S.open) await openTask(S.tasks.has(S.open) ? S.open : null);
});

// ---------- shortcuts ----------

function keys(e) {
  const mod = e.ctrlKey || e.metaKey, busy = $('.veil:not(.out)');
  const actions = { k: openPalette, b: toggleSidebar, j: togglePanel, n: () => newTask(), ',': () => openSettings() };
  if (mod && !e.shiftKey && !e.altKey && actions[e.key.toLowerCase()]) {
    e.preventDefault();
    if (!busy) actions[e.key.toLowerCase()]();
  } else if (mod && e.key === 'Enter' && !busy) {
    if (allowFirst()) e.preventDefault();
  } else if (e.key === 'Escape' && !busy && current()?.running) guard(stop)();
}

/**
 * The window has a browser profile of its own, where nobody is signed in. So pages open in the
 * browser of the user, which only the server can start.
 */
function links(e) {
  const a = e.target.closest('a[href^="http"]');
  if (!a || e.defaultPrevented) return;
  e.preventDefault();
  // A page of the project belongs next to the conversation about it.
  if (S.task && /^http:\/\/(localhost|127\.0\.0\.1|\[::1\])[:/]/.test(a.href)) emit('panel', { tab: 'preview', what: a.href });
  else openLink(a.href);
}

function theme() {
  const light = matchMedia('(prefers-color-scheme: light)').matches;
  const page = document.documentElement, now = S.cfg.theme === 'auto' ? (light ? 'light' : 'dark') : S.cfg.theme;
  const change = () => (page.dataset.theme = now);
  if (page.dataset.theme === now) return;
  // One picture fades into the other, instead of every part changing for itself.
  if (canvas && document.startViewTransition && !matchMedia('(prefers-reduced-motion: reduce)').matches) document.startViewTransition(change);
  else change();
}

export function start(info) {
  Object.assign(S, { info, cfg: info.config, tasks: new Map(info.sessions.map(t => [t.id, t])), folder: info.folders[0]?.path || '' });
  theme();
  matchMedia('(prefers-color-scheme: light)').addEventListener('change', theme);
  if (innerWidth <= 900) document.body.classList.add('noside');
  startSidebar({ settings: page => openSettings(page), palette: openPalette });
  startPanel();
  on('open', draw);
  on('task', () => {
    drawThread();
    drawDock();
    toEnd(true);
    rise($('.thread'), 6);
    focusComposer();
  });
  on('config', theme);
  on('dock', () => dock && S.task && drawDock());
  on('tools', () => $('.tools')?.replaceWith(panelButtons()));
  on('settings', openSettings);
  on('queue', id => id === S.open && drawDock());
  setInterval(() => current()?.running && tick(), 1000);
  addEventListener('keydown', keys);
  addEventListener('click', links);
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) return;
    document.title = 'RCode';
    if (S.unseen.delete(S.open)) emit('tasks');
  });
  draw();
  listen(onEvent, resync);
}

