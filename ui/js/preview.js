// Tab that shows the page the task works on, live: it loads again when a file changes, says what goes
// wrong in it, and lets the user point at a part of it.
import { api, openLink } from './api.js';
import { $, baseName, h, icon, iconButton, onEnter } from './dom.js';
import { guard, menu } from './dialogs.js';
import { L } from './i18n.js';
import { attach, attachPicture } from './composer.js';
import { current, on, S, send } from './state.js';

/** Width and height a page is shown with; nothing for the size of the panel. */
const SIZES = {
  fit: { icon: 'fit', label: L('Panele sığdır', 'Fit the panel') },
  desktop: { icon: 'screen', label: L('Masaüstü', 'Desktop'), hint: '1280', w: 1280 },
  phone: { icon: 'phone', label: L('Telefon', 'Phone'), hint: '390', w: 390, h: 844 },
};
/** What was shown last, by task. */
const last = new Map();
let root, size = 'fit';
/** The page on screen: its origin and path, whether it has answered and opened by itself, and its errors. */
let view = null;

const watching = () => view && root?.isConnected && !root.hidden;
const tell = (rcode, more) => view?.frame.contentWindow?.postMessage({ rcode, ...more }, view.origin);

// ---------- the page ----------

/** Address as people write it: a file by its path, a server without http. */
const readable = v => (v.server ? v.server + (v.path === '/' ? '' : v.path) : decodeURI(v.path.slice(1)) || 'index.html');

const show = guard(async (what, byItself) => {
  const id = S.open, r = await api(`/sessions/${id}/preview`, { what });
  if (S.open !== id || !root.isConnected) return;
  last.set(id, what);
  close();
  const frame = h('iframe', {
    title: L('Önizleme', 'Preview'),
    // It may do what it could do in a browser, except for leading RCode's own window away.
    sandbox: 'allow-scripts allow-same-origin allow-forms allow-modals allow-popups allow-popups-to-escape-sandbox allow-downloads allow-pointer-lock allow-presentation allow-orientation-lock',
    allow: 'autoplay; fullscreen; gamepad; clipboard-read; clipboard-write; camera; microphone; geolocation; accelerometer; gyroscope; magnetometer; midi; xr-spatial-tracking; screen-wake-lock; picture-in-picture; encrypted-media',
  });
  view = { id, frame, origin: r.origin, path: r.path, server: r.server && what.replace(/^\w+:\/\//, '').replace(/^:?(\d+)$/, 'localhost:$1').split(/[/?#]/)[0], alive: false, errors: [], picking: false, byItself };
  draw();
  load();
  if (!r.server) follow(view);
});

/** Loads the page at its address. */
function load() {
  view.alive = false;
  view.errors = [];
  drawErrors();
  view.frame.src = view.origin + view.path;
}

/** Loads it again where it is, if it answers. */
const reload = () => (view.alive ? tell('reload') : load());

/** Loads the page again after changes, as long as it is on screen. */
async function follow(v) {
  while (view === v) {
    if (!watching() || document.hidden) {
      await new Promise(done => setTimeout(done, 500));
      continue;
    }
    try {
      const { changed } = await api(`/sessions/${v.id}/preview/wait?origin=${encodeURIComponent(v.origin)}`);
      if (changed && view === v) reload();
    } catch {
      await new Promise(done => setTimeout(done, 3000));
    }
  }
}

function close() {
  view?.frame.remove();
  view = null;
}

function fit() {
  const box = $('.stage', root), s = SIZES[size];
  if (!box || !view) return;
  const { clientWidth: w, clientHeight: hh } = box, style = view.frame.style;
  box.className = 'stage ' + size;
  if (!s.w) return (style.cssText = '');
  const height = s.h || (hh * s.w) / w, scale = Math.min(1, (w - (s.h ? 32 : 0)) / s.w, s.h ? (hh - 32) / s.h : 1);
  style.cssText = `width:${s.w}px;height:${height}px;transform:scale(${scale})${s.h ? `;left:${(w - s.w * scale) / 2}px;top:${Math.max(16, (hh - height * scale) / 2)}px` : ''}`;
}

// ---------- pointing ----------

function point(on) {
  if (!view) return;
  view.picking = on;
  tell('pick', { on });
  $('.point', root)?.setAttribute('aria-pressed', String(on));
  // The hint takes the place of the address. Anything new on the page would move what the user aims at.
  $('.phead', root)?.classList.toggle('pointing', on);
}

/** Adds what was clicked to the message, in the words the model needs to find it in the code. */
function picked(f) {
  const [x, y, w, hh] = f.rect, [vw, vh] = f.view;
  const lines = [
    `The user pointed at this element in the live preview of ${view.server ? 'http://' + view.server + f.path : readable({ path: f.path })} (viewport ${vw}×${vh}):`,
    `Selector: ${f.selector}`,
    f.source && `Source: ${f.source}`,
    f.point ? `Point: ${f.point[0]}, ${f.point[1]} of ${w}×${hh} (${f.point[2]}% from the left, ${f.point[3]}% from the top)${f.picture ? '. The picture shows the canvas at that moment; the ring marks the point.' : ''}` : `Size: ${w}×${hh}, at ${x}, ${y}`,
    `HTML: ${f.html}`,
    !f.point && `Computed style: ${f.styles}`,
  ];
  const label = f.point ? L('sahnedeki nokta', 'point in the scene') : f.text && f.text.length < 60 ? f.text : f.name;
  attach(label, lines.filter(Boolean).join('\n'), 'point');
  if (f.picture) attachPicture(f.picture);
}

// ---------- errors ----------

const KINDS = { load: [L('Yüklenemedi:', 'Could not load:'), 'Could not load'], request: [L('İstek başarısız:', 'Request failed:'), 'Request failed:'], script: ['', ''], console: ['', 'console.error:'] };

function drawErrors() {
  const line = $('.trouble', root), errors = view?.errors || [];
  if (!line) return;
  // While the agent is still writing, half of the files are missing. That is no news.
  line.hidden = !errors.length || !!current()?.running;
  if (line.hidden) return;
  const [first] = errors, text = `${KINDS[first.kind][0]} ${first.text.split('\n')[0]}`.trim();
  const all = errors.map(e => `- ${KINDS[e.kind][1]} ${e.text}${e.n > 1 ? ` (${e.n} times)` : ''}`.replace(/^- +/, '- ')).join('\n');
  const report = [errors.length > 1 ? L(`${errors.length} sayfa hatası`, `${errors.length} page errors`) : L('Sayfa hatası', 'Page error'), `Errors in the live preview of ${readable(view)}:\n${all}`];
  const done = () => {
    view.errors = [];
    drawErrors();
  };
  line.replaceChildren(
    icon('warn', 's'),
    h('span.cut.grow', { title: errors.map(e => e.text).join('\n\n') }, text),
    errors.length > 1 && h('span.num', `+${errors.length - 1}`),
    iconButton('plus', L('Mesaja ekle', 'Add to the message'), () => {
      attach(...report, 'warn');
      done();
    }),
    h('button.btn.small', {
      onclick: guard(async () => {
        await send(view.id, { text: L('Sayfadaki hataları düzelt.', 'Fix the errors on the page.'), images: [], attachments: [{ title: report[0], text: report[1] }] });
        done();
      }),
    }, L('Düzelt', 'Fix')));
}

function trouble({ kind, text }) {
  if (!KINDS[kind] || typeof text !== 'string') return;
  const head = t => t.split('\n')[0].replace(/^Uncaught /, ''), { errors } = view;
  const same = errors.find(e => head(e.text) === head(text));
  if (same) same.n++;
  else if (errors.length < 30) errors.push({ kind, text, n: 1 });
  drawErrors();
}

// ---------- what the page says ----------

addEventListener('message', e => {
  if (!view || e.source !== view.frame.contentWindow || e.origin !== view.origin) return;
  const m = e.data || {};
  if (m.rcode === 'start') {
    Object.assign(view, { alive: true, errors: [] });
    if (view.picking) tell('pick', { on: true });
    drawErrors();
  } else if (m.rcode === 'page' && typeof m.path === 'string') {
    view.path = m.path;
    const field = $('.at', root);
    if (field && document.activeElement !== field) field.value = readable(view);
  } else if (m.rcode === 'error') trouble(m);
  else if (m.rcode === 'picked' && view.picking) {
    point(false);
    if (m.found) picked(m.found);
  } else if (m.rcode === 'open' && /^https?:\/\//.test(m.url) && navigator.userActivation?.isActive !== false) openLink(m.url);
});

on('tasks', () => view && drawErrors());

addEventListener('keydown', e => {
  if (e.key !== 'Escape' || !view?.picking) return;
  e.stopImmediatePropagation();
  point(false);
}, true);

// ---------- the tab ----------

function draw() {
  const where = h('input.at', { value: readable(view), 'aria-label': L('Adres', 'Address'), spellcheck: 'false', onfocus: () => where.select() });
  onEnter(where, () => {
    where.blur();
    show(where.value);
  });
  const sizes = e => menu(e.currentTarget, Object.entries(SIZES).map(([k, s]) => ({
    icon: s.icon, label: s.label, hint: s.hint, on: size === k,
    run: () => {
      size = k;
      draw.size.replaceChildren(icon(s.icon));
      fit();
    },
  })), { width: 220, right: true });
  draw.size = iconButton(SIZES[size].icon, L('Boyut', 'Size'), sizes);
  const outside = () => openLink(view.server ? 'http://' + view.server + view.path : view.origin + view.path);
  root.replaceChildren(
    h('div.phead',
      iconButton('again', L('Yenile', 'Reload'), reload),
      h('div.address', icon(view.server ? 'globe' : 'file', 's'), where, h('span.cut', L('Değişmesini istediğin yere tıkla. Esc: vazgeç', 'Click what you want to change. Esc cancels'))),
      h('button.btn.small.point', { onclick: () => point(!view.picking), 'aria-pressed': 'false', title: L('Sayfada bir yer göster', 'Point at something on the page') }, icon('point', 's'), L('Göster', 'Point')),
      draw.size,
      iconButton('out', L('Kendi tarayıcımda aç', 'Open in my browser'), outside)),
    h('div.stage', view.frame),
    h('div.trouble', { hidden: true }));
  new ResizeObserver(fit).observe($('.stage', root));
  fit();
}

const isPage = p => /\.html?$/i.test(p);

/** What this task has made so far and can be looked at: a running server, or a page it has written. */
export function known() {
  const url = current()?.bg.findLast(b => b.url)?.url;
  if (url) return url;
  const written = (S.task?.messages || []).filter(m => m.role === 'tool' && m.ok && isPage(m.meta?.path || '')).map(m => m.meta.path);
  return written.findLast(p => /^index\./i.test(baseName(p))) || written.at(-1) || null;
}

/** The same, but only if it is sure to be worth a look without being asked for. */
export async function worth() {
  const what = known();
  if (!what || !isPage(what)) return what;
  const { pages, starts } = await api(`/sessions/${S.open}/preview`);
  return !starts.length && pages.includes(what.replaceAll('\\', '/')) ? what : null;
}

/** Whether the page on screen may make room for a better one, because nobody has asked for it. */
export const replaceable = () => !view || !!view.byItself;

/** Lists what can be shown while nothing is. */
async function offer() {
  const id = S.open, { pages, starts } = await api(`/sessions/${id}/preview`);
  if (S.open !== id || view) return;
  const servers = current().bg.filter(b => b.url);
  // With only one thing to look at there is nothing to choose.
  if (servers.length === 1) return show(servers[0].url);
  if (!servers.length && !starts.length && pages.length && /^index\.html?$/i.test(pages[0])) return show(pages[0]);
  const row = (glyph, text, about, run) => h('button.item', { onclick: run }, icon(glyph), h('span.grow', h('span.cut', text), about && h('small', about)));
  const free = h('input.input', { placeholder: 'localhost:3000', 'aria-label': L('Adres', 'Address'), spellcheck: 'false' });
  onEnter(free, () => free.value.trim() && show(free.value));
  const rows = [
    ...servers.map(b => row('globe', b.url.replace(/^http:\/\//, ''), b.cmd, () => show(b.url))),
    ...starts.map(cmd => row('terminal', cmd, L('Projeyi çalıştır ve burada göster', 'Start the project and show it here'), () => run(cmd))),
    ...pages.map(p => row('file', baseName(p), p === baseName(p) ? '' : p, () => show(p))),
  ];
  root.replaceChildren(h('div.offer',
    rows.length ? h('div', rows) : h('div.empty', icon('eye'), h('p', L('Projenin sayfası burada canlı görünür. Bir HTML dosyası ya da çalışan bir sunucu olunca buradan açabilirsin.', 'The page of the project appears here, live. Open it from here as soon as there is an HTML file or a running server.'))),
    h('h5', L('Çalışan bir sunucunun adresi', 'Address of a running server')), free));
}

// ---------- starting the project ----------

/** Starts the project and shows what it prints until its page answers. */
const run = guard(async cmd => {
  const id = S.open, { pid } = await api(`/sessions/${id}/run`, { cmd });
  const screen = h('pre.screen'), acts = h('div.trouble'), mine = root;
  const stop = guard(() => api(`/sessions/${id}/kill`, { pid }));
  root.replaceChildren(h('div.phead', h('i.spin'), h('span.path.grow', { title: cmd }, h('bdi', cmd)), h('button.btn.small', { onclick: stop }, L('Durdur', 'Stop'))), h('div.log', screen), acts);
  acts.hidden = true;
  while (S.open === id && screen.isConnected && mine === root) {
    const p = await api(`/sessions/${id}/process/${pid}`), box = screen.parentElement;
    const end = box.scrollHeight - box.scrollTop - box.clientHeight < 40;
    screen.textContent = p.out || L('Başlatılıyor', 'Starting');
    if (end) box.scrollTop = box.scrollHeight;
    if (p.url) return show(p.url);
    if (p.ended) {
      $('.phead', root).replaceChildren(iconButton('turn', L('Geri', 'Back'), guard(offer), { class: 'back' }), h('span.path.grow', h('bdi', cmd)));
      acts.hidden = false;
      const report = `I ran \`${cmd}\` (exit code ${p.code ?? 'none'}):\n${p.out.trim() || '(no output)'}`;
      acts.replaceChildren(icon('warn', 's'), h('span.cut.grow', L(`Kapandı, çıkış kodu ${p.code ?? 'yok'}`, `It ended with exit code ${p.code ?? 'none'}`)),
        h('button.btn.small', { onclick: () => run(cmd) }, L('Tekrar dene', 'Try again')),
        h('button.btn.small', { onclick: () => attach('$ ' + cmd, report, 'terminal') }, L('Mesaja ekle', 'Add to message')));
      return;
    }
    await new Promise(done => setTimeout(done, 500));
  }
});

export default {
  icon: 'eye',
  label: L('Önizleme', 'Preview'),
  /** Keeps running behind the other tabs. */
  stays: true,
  wide: true,
  async draw(body, { what, byItself }) {
    const other = view && (view.id !== S.open || !body.contains(view.frame));
    root = body;
    if (other) close();
    if (what && !(view && last.get(S.open) === what)) return show(what, byItself);
    if (view || $('.log', root)) return;
    return last.has(S.open) ? show(last.get(S.open)) : offer();
  },
  close,
  /** Files of the task have changed. A page from a server of its own may not have noticed. */
  changed: () => view?.server && watching() && tell('changed'),
};
