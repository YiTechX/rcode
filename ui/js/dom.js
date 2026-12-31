// Building blocks for the page: elements, icons and motion.

export const $ = (q, root = document) => root.querySelector(q);

/**
 * Creates an element: h('div.card#id', { onclick }, 'text', child, ...).
 * Text is always inserted as text. `html` is the only way to insert markup, and only
 * markdown.js, which escapes its input, produces values for it.
 */
export function h(tag, attrs, ...children) {
  if (attrs == null || typeof attrs !== 'object' || attrs instanceof Node || Array.isArray(attrs)) {
    children.unshift(attrs);
    attrs = {};
  }
  const [, name, rest] = tag.match(/^([\w-]*)(.*)$/);
  const e = document.createElement(name || 'div');
  for (const [part] of rest.matchAll(/[.#][\w-]+/g)) part[0] === '#' ? (e.id = part.slice(1)) : e.classList.add(part.slice(1));
  if (e.tagName === 'BUTTON') e.type = 'button';
  for (const [k, v] of Object.entries(attrs)) {
    if (v == null || v === false) continue;
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (k === 'html') e.innerHTML = v;
    else if (k === 'class') e.className += ' ' + v;
    else if (k === 'value') e.value = v;
    else e.setAttribute(k, v === true ? '' : v);
  }
  e.append(...children.flat(3).filter(c => c != null && c !== false));
  return e;
}

/** Runs `fn` when Enter is pressed in a field. */
export const onEnter = (field, fn) => field.addEventListener('keydown', e => e.key === 'Enter' && !e.isComposing && fn());

// Drawn on a 24-pixel grid with thin round strokes.
const PATHS = {
  plus: 'M12 5v14M5 12h14',
  search: 'M11 4.500a6.500 6.500 0 1 0 0 13 6.500 6.500 0 0 0 0-13ZM20 20l-4.400-4.400',
  phone: 'M9 3.500h6a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2ZM10.500 17.500h3',
  gear: 'M4 7.500h9M17 7.500h3M4 16.500h3M11 16.500h9M15 5.500a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM9 14.500a2 2 0 1 0 0 4 2 2 0 0 0 0-4Z',
  side: 'M7 4.500h10A3.500 3.500 0 0 1 20.500 8v8a3.500 3.500 0 0 1-3.500 3.500H7A3.500 3.500 0 0 1 3.500 16V8A3.500 3.500 0 0 1 7 4.500ZM9.500 4.500v15',
  close: 'M6.500 6.500l11 11M17.500 6.500l-11 11',
  check: 'M5.500 12.500l4.300 4.300L18.500 7.500',
  turn: 'M9.500 6l6 6-6 6',
  down: 'M7 10l5 5 5-5',
  arrow: 'M12 19V5.500M6 11.500l6-6 6 6',
  more: 'M6 11.600a.4.4 0 1 0 0 .8.4.4 0 0 0 0-.8ZM12 11.600a.4.4 0 1 0 0 .8.4.4 0 0 0 0-.8ZM18 11.600a.4.4 0 1 0 0 .8.4.4 0 0 0 0-.8Z',
  folder: 'M3.500 8A2.500 2.500 0 0 1 6 5.500h3l2.200 2.500H18a2.500 2.500 0 0 1 2.500 2.500V16a2.500 2.500 0 0 1-2.500 2.500H6A2.500 2.500 0 0 1 3.500 16Z',
  file: 'M13.500 3.500H8A2.500 2.500 0 0 0 5.500 6v12A2.500 2.500 0 0 0 8 20.500h8a2.500 2.500 0 0 0 2.500-2.500V8.500ZM13.500 3.500v5h5',
  edit: 'M4.500 19.500l1-4L15.800 5.200a1.900 1.900 0 0 1 2.800 0 1.900 1.900 0 0 1 0 2.800L8.500 18.500Z',
  terminal: 'M5.500 7.500l4.500 4.500-4.500 4.500M12.500 17h6',
  globe: 'M12 3.500a8.500 8.500 0 1 0 0 17 8.500 8.500 0 0 0 0-17ZM3.500 12h17M12 3.500c4.700 5 4.700 12 0 17M12 3.500c-4.700 5-4.700 12 0 17',
  branch: 'M7 4.500a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM7 15.500a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM17 6.500a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM7 8.500v7M17 10.500c0 3-3 3.500-6 3.700-2 .1-4 .5-4 1.300',
  diff: 'M12 5v8M8 9h8M8 18h8',
  image: 'M7 4.500h10A3.500 3.500 0 0 1 20.500 8v8a3.500 3.500 0 0 1-3.500 3.500H7A3.500 3.500 0 0 1 3.500 16V8A3.500 3.500 0 0 1 7 4.500ZM4 16.500l4.500-4.500 4 4 2.500-2.500 5 5M15.500 9h.01',
  list: 'M9.500 7h10M9.500 12h10M9.500 17h10M5 7h.01M5 12h.01M5 17h.01',
  warn: 'M12 5L3.800 19h16.400ZM12 10.500v3.500M12 16.500h.01',
  plan: 'M5 6.500h14M5 12h14M5 17.500h8',
  safe: 'M12 3.500l7 2.800v5.200c0 4.300-2.900 7.300-7 9-4.100-1.700-7-4.700-7-9V6.300ZM9 12l2.200 2.200L15.200 10',
  sandbox: 'M12 3.500l7.500 4.200v8.600L12 20.500l-7.500-4.200V7.700ZM4.500 7.700L12 12l7.500-4.300M12 12v8.500',
  turbo: 'M13 3.500L5.500 13.500h6L10.500 20.500l8-10.500h-6Z',
  full: 'M8 11V8a4 4 0 0 1 7.600-1.700M7.500 11h9a1.500 1.500 0 0 1 1.500 1.500v5a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2v-5A1.500 1.500 0 0 1 7.500 11ZM12 14.500v2',
  undo: 'M9 14.500l-4.500-4.500L9 5.500M4.500 10H14a5 5 0 0 1 0 10h-3',
  copy: 'M10.500 8.500h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2ZM5.500 15.500a1.500 1.500 0 0 1-1-1.500V6.500a2 2 0 0 1 2-2H14a1.500 1.500 0 0 1 1.500 1',
  pin: 'M9 4.500h6l-.8 5.500 3.300 3.500H6.500L9.800 10ZM12 13.500v6',
  trash: 'M5 7h14M10 7V5h4v2M7 7l.8 11.200a1.500 1.500 0 0 0 1.500 1.300h5.400a1.500 1.500 0 0 0 1.500-1.300L17 7',
  download: 'M12 4.500v10M7.500 10.500l4.500 4.500 4.500-4.500M5 19.500h14',
  brain: 'M12 4v2.500M12 17.500V20M4 12h2.500M17.500 12H20M6.500 6.500l1.700 1.700M15.800 15.800l1.700 1.700M17.500 6.500l-1.700 1.700M8.200 15.800l-1.700 1.700',
  plug: 'M9 3.500V8M15 3.500V8M6.500 8h11v3.500a5.500 5.500 0 0 1-11 0ZM12 17v3.500',
  help: 'M12 3.500a8.500 8.500 0 1 0 0 17 8.500 8.500 0 0 0 0-17ZM9.700 9.500a2.400 2.400 0 1 1 3.300 2.300c-.7.300-1 .8-1 1.700M12 16.500h.01',
  explore: 'M12 3.500a8.500 8.500 0 1 0 0 17 8.500 8.500 0 0 0 0-17ZM15.500 8.500l-2 5-5 2 2-5Z',
  target: 'M12 3.500a8.500 8.500 0 1 0 0 17 8.500 8.500 0 0 0 0-17ZM12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8ZM12 12h.01',
  chart: 'M5 19.500v-6M10 19.500v-11M15 19.500v-8M20 19.500V5',
  key: 'M8 9.500a4.500 4.500 0 1 0 4.300 5.800L13.500 14h2v-2h2l2.500-2.500V6.500H17L11 12.300A4.500 4.500 0 0 0 8 9.500ZM7.500 15h.01',
  chip: 'M8 6.500h8A1.500 1.500 0 0 1 17.500 8v8a1.500 1.500 0 0 1-1.500 1.500H8A1.500 1.500 0 0 1 6.500 16V8A1.500 1.500 0 0 1 8 6.500ZM10 3.500v3M14 3.500v3M10 17.500v3M14 17.500v3M3.500 10h3M3.500 14h3M17.500 10h3M17.500 14h3',
  brush: 'M12 3.500a8.500 8.500 0 1 0 0 17ZM12 3.500a8.500 8.500 0 0 1 0 17',
  slash: 'M15.500 4.500l-7 15',
  book: 'M12 6.500C10 5 7.500 4.500 4.500 4.800v13c3-.3 5.500.2 7.500 1.700 2-1.500 4.500-2 7.500-1.700v-13C16.500 4.500 14 5 12 6.500ZM12 6.500v13',
  link: 'M10 14a4 4 0 0 0 5.700 0l3-3A4 4 0 0 0 13 5.300l-1 1M14 10a4 4 0 0 0-5.700 0l-3 3A4 4 0 0 0 11 18.700l1-1',
  eye: 'M3 12c2.300-4.300 5.300-6.500 9-6.500s6.700 2.200 9 6.500c-2.300 4.300-5.300 6.500-9 6.500S5.300 16.300 3 12ZM12 9.200a2.800 2.800 0 1 0 0 5.600 2.800 2.800 0 0 0 0-5.600Z',
  again: 'M19 12a7 7 0 1 1-2.200-5.100M19.500 4v4.200h-4.200',
  point: 'M8 3.500v2.500M3.500 8H6M4.800 4.800l1.700 1.700M10 10l9.500 3.600-4.200 1.700-1.700 4.200Z',
  code: 'M8.500 7.500L4 12l4.500 4.500M15.500 7.500L20 12l-4.500 4.500',
  fit: 'M4.500 8.500v-2a2 2 0 0 1 2-2h2M15.500 4.500h2a2 2 0 0 1 2 2v2M19.500 15.500v2a2 2 0 0 1-2 2h-2M8.500 19.500h-2a2 2 0 0 1-2-2v-2',
  phone: 'M9 3.500h6A2 2 0 0 1 17 5.500v13a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2v-13A2 2 0 0 1 9 3.500ZM11 17.500h2',
  screen: 'M5.500 5h13a2 2 0 0 1 2 2v7.500a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2ZM8.500 19.500h7M12 16.500v3',
  share: 'M12 14.500V4.500M8.500 7.500L12 4l3.500 3.500M7 11H6.500a1.500 1.500 0 0 0-1.500 1.500v5A1.500 1.500 0 0 0 6.500 19h11a1.500 1.500 0 0 0 1.500-1.500v-5a1.500 1.500 0 0 0-1.500-1.500H17',
  out: 'M13.500 5H19v5.500M19 5l-8 8M10 6H7a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2v-3',
  circle: 'M12 6a6 6 0 1 0 0 12 6 6 0 0 0 0-12Z',
};

/** Turns markup into an element. Only for drawings that are written in these files. */
export function svg(markup) {
  const t = document.createElement('template');
  t.innerHTML = markup;
  return t.content.firstChild;
}

export const icon = (name, extra = '') =>
  svg(`<svg class="i ${extra}" viewBox="0 0 24 24" aria-hidden="true"><path d="${PATHS[name] || PATHS.circle}"/></svg>`);

/** Square button with an icon and a name for screen readers and the tooltip. */
export const iconButton = (name, label, onclick, extra = {}) =>
  h('button.ib', { 'aria-label': label, title: label, onclick, ...extra }, icon(name));

const SOFT = 'cubic-bezier(.16, 1, .3, 1)';

/** Lets something new come up into its place. */
export function rise(e, y = 10) {
  if (!calm.matches) e?.animate([{ opacity: 0, transform: `translateY(${y}px)` }, {}], { duration: 380, easing: SOFT });
}
const calm = matchMedia('(prefers-reduced-motion: reduce)');

/**
 * Runs `change`, which moves things on the page, and lets the elements slide from their old place.
 * The page is laid out once. The movement itself is a transform, which the graphics card does at
 * the full refresh rate of the screen even while scripts are busy.
 */
export function glide(elements, change) {
  const middle = e => {
    const r = e.getBoundingClientRect();
    return r.width && r.left + r.width / 2;
  };
  const before = elements.map(middle);
  change();
  if (calm.matches) return;
  elements.forEach((e, i) => {
    const now = middle(e), x = before[i] && now && before[i] - now;
    if (x) e.animate([{ transform: `translateX(${x}px)` }, { transform: 'none' }], { duration: 340, easing: SOFT });
  });
}

/**
 * Lets an element travel from where `old`, the rectangle of its predecessor, was. With `mark` only its
 * background moves, which is how the mark of the chosen one gets from one to the next.
 */
export function travel(e, old, { mark, ms = 460 } = {}) {
  if (!e || !old?.width || calm.matches) return;
  const now = e.getBoundingClientRect(), half = r => r.left + r.width / 2;
  const x = half(old) - half(now), y = old.top - now.top;
  if (!now.width || (Math.abs(x) < 1 && Math.abs(y) < 1)) return;
  e.animate([{ transform: `translate(${x}px, ${y}px)` }, { transform: 'none' }], { duration: ms, easing: SOFT, pseudoElement: mark ? '::before' : undefined });
}

/** Slides a side surface in or out by its own width. Resolves when it is done. */
export async function slide(e, x, out) {
  if (calm.matches) return;
  const steps = [{ transform: `translateX(${x}px)` }, { transform: 'none' }];
  await e.animate(out ? steps.reverse() : steps, { duration: 340, easing: SOFT }).finished.catch(() => {});
}

/** Segmented control. `options` is a list of [value, label]. */
export function segments(options, value, onchange) {
  const box = h('div.seg', { role: 'group' }, options.map(([v, label]) => h('button', {
    'aria-pressed': String(v === value),
    onclick: e => {
      const now = e.currentTarget, old = [...box.children].find(b => b.getAttribute('aria-pressed') === 'true');
      for (const b of box.children) b.setAttribute('aria-pressed', String(b === now));
      if (old && old !== now && !calm.matches) {
        const from = `translateX(${old.offsetLeft - now.offsetLeft}px)`;
        now.animate([{ transform: from, width: old.offsetWidth + 'px' }, { transform: 'none', width: now.offsetWidth + 'px' }], { duration: 320, easing: SOFT, pseudoElement: '::before' });
      }
      onchange(v);
    },
  }, label)));
  return box;
}

export function toggle(on, onchange, label) {
  const b = h('button.switch', { role: 'switch', 'aria-checked': String(!!on), 'aria-label': label });
  b.onclick = () => {
    const v = b.getAttribute('aria-checked') !== 'true';
    b.setAttribute('aria-checked', String(v));
    onchange(v);
  };
  return b;
}

/** Last part of a path. */
export const baseName = p => p.split(/[\\/]/).filter(Boolean).pop() || p;

export async function copyText(text, button) {
  await navigator.clipboard.writeText(text);
  if (!button) return;
  const old = [...button.childNodes];
  button.replaceChildren(icon('check', 's'));
  setTimeout(() => button.replaceChildren(...old), 1200);
}

/** Calls `f` once, `ms` after the last request. */
export function later(ms, f) {
  let timer;
  return (...a) => {
    clearTimeout(timer);
    timer = setTimeout(() => f(...a), ms);
  };
}
