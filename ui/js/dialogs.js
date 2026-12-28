// Things that open above the page: toasts, menus, sheets and the folder picker.
import { api } from './api.js';
import { $, h, icon, onEnter } from './dom.js';
import { L } from './i18n.js';

export function toast(text) {
  const t = h('div.toast', text);
  $('#toasts').append(t);
  setTimeout(() => t.remove(), Math.max(3500, text.length * 60));
}

/** Wraps a handler so that a failure is shown instead of lost. */
export const guard = f => async (...a) => {
  try {
    return await f(...a);
  } catch (e) {
    console.error(e);
    toast(e.message);
  }
};

// ---------- menus ----------

let openPop = null;

export function closePop() {
  if (!openPop) return;
  const { pop, anchor } = openPop;
  openPop = null;
  anchor.setAttribute('aria-expanded', 'false');
  pop.classList.add('out');
  setTimeout(() => pop.remove(), 140);
}

/** Opens content next to its button; a second click closes it. */
export function popover(anchor, content, { width, right } = {}) {
  const again = openPop?.anchor === anchor;
  closePop();
  if (again) return;
  const pop = h('div.pop', { role: 'dialog' }, content);
  if (width) pop.style.width = width + 'px';
  document.body.append(pop);
  const a = anchor.getBoundingClientRect(), gap = 7;
  // What belongs to the message box opens away from it, so that it never covers what is being written.
  const w = pop.offsetWidth, up = anchor.closest('.dock') || innerHeight - a.bottom < Math.min(pop.offsetHeight + gap, 320);
  const above = up && a.top > innerHeight - a.bottom;
  const room = (above ? a.top : innerHeight - a.bottom) - gap - 10;
  pop.style.maxHeight = room + 'px';
  const left = Math.max(10, Math.min(right ? a.right - w : a.left, innerWidth - w - 10));
  pop.style.left = left + 'px';
  // Tied to the edge it grows from, so that content may change its height.
  if (above) pop.style.bottom = innerHeight - a.top + gap + 'px';
  else pop.style.top = a.bottom + gap + 'px';
  pop.style.setProperty('--from', `${a.left + a.width / 2 - left}px ${above ? '100%' : '0'}`);
  anchor.setAttribute('aria-expanded', 'true');
  openPop = { pop, anchor };
  return pop;
}

/**
 * Menu of actions. An entry is '-' for a line, a text for a heading, or
 * { icon, label, about, hint, on, bad, run }.
 */
export function menu(anchor, entries, options = {}) {
  const items = entries.filter(Boolean).map(x => {
    if (x === '-') return h('hr');
    if (typeof x === 'string') return h('h6', x);
    const glyph = typeof x.icon === 'string' ? icon(x.icon) : x.icon;
    return h('button.item', {
      role: 'menuitem', class: x.bad && 'bad',
      onclick: guard(async () => {
        closePop();
        await x.run();
      }),
    }, glyph, h('span.grow', h('span', x.label), x.about && h('small', x.about)), x.hint && h('kbd', x.hint), x.on && icon('check', 's tick'));
  });
  const pop = popover(anchor, items, options);
  if (!pop) return;
  pop.setAttribute('role', 'menu');
  arrows(pop, '.item');
  $('.item', pop)?.focus({ focusVisible: false });
}

/** Moves the focus with the arrow keys. */
function arrows(root, selector) {
  root.addEventListener('keydown', e => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const list = [...root.querySelectorAll(selector)].filter(x => x.offsetParent);
    const i = list.indexOf(document.activeElement);
    list[(i + step + list.length) % list.length]?.focus();
  });
}

addEventListener('pointerdown', e => {
  if (openPop && !openPop.pop.contains(e.target) && !openPop.anchor.contains(e.target)) closePop();
});
addEventListener('resize', closePop);
// A click into the page of the preview is not seen here, but it takes the focus away.
addEventListener('blur', closePop);
addEventListener('keydown', e => {
  if (e.key !== 'Escape' || !openPop) return;
  e.stopImmediatePropagation();
  openPop.anchor.focus({ focusVisible: false });
  closePop();
}, true);

// ---------- sheets ----------

/** Shows content over the page. Returns a function that closes it. */
export function overlay(content, onclose) {
  const before = document.activeElement;
  const veil = h('div.veil', { onpointerdown: e => e.target === veil && close() }, content);
  const close = () => {
    if (!veil.isConnected || veil.classList.contains('out')) return;
    veil.classList.add('out');
    setTimeout(() => veil.remove(), 140);
    removeEventListener('keydown', keys, true);
    before?.focus?.({ focusVisible: false });
    onclose?.();
  };
  const keys = e => {
    const top = [...document.querySelectorAll('.veil:not(.out)')].pop() === veil;
    if (!top) return;
    if (e.key === 'Escape' && !openPop) {
      e.stopImmediatePropagation();
      close();
    } else if (e.key === 'Tab') {
      const f = [...veil.querySelectorAll('button:not(:disabled),input,textarea,select,a[href]')].filter(x => x.offsetParent);
      const edge = e.shiftKey ? f[0] : f[f.length - 1];
      if (document.activeElement === edge || !veil.contains(document.activeElement)) {
        e.preventDefault();
        (e.shiftKey ? f[f.length - 1] : f[0])?.focus();
      }
    }
  };
  addEventListener('keydown', keys, true);
  document.body.append(veil);
  return close;
}

/** Sheet with a title, content and buttons. A button is [label, class, handler]; the handler may return false to stay. */
export function sheet({ title, body, actions = [], width, onclose }) {
  const box = h('div.sheet', { role: 'dialog', 'aria-modal': 'true', 'aria-label': title }, h('h3', title), h('div.body', body));
  if (width) box.style.width = `min(${width}px, 100%)`;
  if (actions.length) {
    box.append(h('div.acts', actions.map(([label, kind, run]) => h('button.btn', {
      class: kind,
      onclick: guard(async e => {
        const b = e.currentTarget;
        b.disabled = true;
        try {
          if ((await run?.()) !== false) close();
        } finally {
          b.disabled = false;
        }
      }),
    }, label))));
  }
  const close = overlay(box, onclose);
  ($('input,textarea,.btn.main', box) || box).focus?.({ focusVisible: false });
  return close;
}

export const cancel = () => [L('Vazgeç', 'Cancel'), ''];

/** Asks before something that cannot be taken back. */
export const confirm = (title, text, label, kind = 'main') =>
  new Promise(done => sheet({ title, body: h('p', text), actions: [cancel(), [label, kind, () => done(true)]], onclose: () => done(false) }));

/** Asks for one line of text. */
export const prompt = (title, value = '', label = L('Kaydet', 'Save'), placeholder = '') =>
  new Promise(done => {
    const input = h('input.input', { value, placeholder, 'aria-label': title });
    const ok = () => done(input.value.trim());
    const close = sheet({ title, body: input, actions: [cancel(), [label, 'main', ok]], onclose: () => done('') });
    input.onkeydown = e => {
      if (e.key !== 'Enter') return;
      ok();
      close();
    };
    input.select();
  });

// ---------- choosing a folder ----------

export function pickFolder(start = '') {
  return new Promise(done => {
    const where = h('input.input', { 'aria-label': L('Klasör yolu', 'Folder path'), spellcheck: 'false' });
    const list = h('div.folders');
    let now = null;
    const go = guard(async path => {
      now = await api('/fs?path=' + encodeURIComponent(path));
      where.value = now.path;
      const at = n => now.path.replace(/[\\/]$/, '') + now.sep + n;
      list.replaceChildren(
        ...now.drives.map(d => h('button.item', { onclick: () => go(d) }, icon('folder'), d)),
        now.parent && h('button.item', { onclick: () => go(now.parent) }, icon('arrow'), L('Üst klasör', 'Parent folder')),
        ...now.dirs.map(n => h('button.item', { onclick: () => go(at(n)) }, icon('folder'), h('span.cut', n))),
      );
      list.scrollTop = 0;
    });
    onEnter(where, () => go(where.value));
    const create = guard(async () => {
      const name = await prompt(L('Yeni klasör', 'New folder'), '', L('Oluştur', 'Create'), L('Klasör adı', 'Folder name'));
      if (name) go((await api('/fs/mkdir', { parent: now.path, name })).path);
      return false;
    });
    sheet({
      title: L('Klasör seç', 'Choose a folder'),
      body: [where, list],
      width: 560,
      actions: [
        [L('Yeni klasör', 'New folder'), 'left', create],
        cancel(),
        [L('Bu klasörü seç', 'Use this folder'), 'main', () => done(now.path)],
      ],
      onclose: () => done(null),
    });
    arrows(list, '.item');
    go(start);
  });
}
