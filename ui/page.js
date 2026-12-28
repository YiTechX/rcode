// Runs inside every page of the live preview, before the page's own scripts. It tells RCode's window what
// goes wrong and where the page is, and lets the user point at something. In any other window it does nothing.
(() => {
  document.currentScript?.remove();
  const own = ['http://127.0.0.1:__PORT__', 'http://localhost:__PORT__'];
  if (parent === window || parent !== top) return;
  const to = location.ancestorOrigins ? location.ancestorOrigins[0] : own[0];
  if (!own.includes(to)) return;
  /** Address of the local server the page comes from; empty for files. */
  const server = '__SERVER__';
  const say = (rcode, more) => parent.postMessage({ rcode, ...more }, to);
  /** Addresses without the random name, as the project knows them. */
  const plain = text => String(text).replaceAll(location.origin, '');

  // ---------- where the page is ----------

  const where = () => say('page', { path: location.pathname + location.search + location.hash, title: document.title });
  say('start');
  addEventListener('DOMContentLoaded', where);
  addEventListener('load', where);
  if (window.navigation) navigation.addEventListener('currententrychange', where);
  else for (const e of ['popstate', 'hashchange']) addEventListener(e, where);

  // ---------- what goes wrong ----------

  const report = (kind, text) => say('error', { kind, text: plain(text).slice(0, 700) });
  const show = v => {
    try {
      return v instanceof Error ? v.stack || String(v) : typeof v === 'object' && v ? JSON.stringify(v) : String(v);
    } catch {
      return '[object]';
    }
  };
  addEventListener('error', e => {
    const t = e.target;
    if (t && t !== window) report('load', t.src || t.href || t.localName);
    else report('script', e.error?.stack || `${e.message} (${e.filename}:${e.lineno}:${e.colno})`);
  }, true);
  addEventListener('unhandledrejection', e => report('script', show(e.reason)));
  const log = console.error;
  console.error = function (...a) {
    // The first text may say where the others go.
    const rest = a.slice(1), first = typeof a[0] === 'string' ? a[0].replace(/%[sdifoOc]/g, m => (rest.length ? (m === '%c' ? (rest.shift(), '') : show(rest.shift())) : m)) : show(a[0]);
    report('console', [first, ...rest.map(show)].join(' '));
    return log.apply(this, a);
  };

  // ---------- requests ----------

  const [name] = location.hostname.split('.');
  /**
   * A server on another port lets only certain pages read its answers, such as http://localhost:5173. So
   * requests to it take a way on which RCode tells it the page's real address.
   */
  const route = url => {
    const m = server && /^http:\/\/(?:localhost|127\.0\.0\.1|\[::1\]):(\d+)(?=[/?#]|$)/.exec(url);
    if (!m || m[1] === '__PORT__' || m[1] === location.port) return url;
    return (m[1] === server.split(':')[1] ? location.origin : `http://${name}-${m[1]}.localhost:${location.port}`) + url.slice(m[0].length);
  };
  // Live connections take the same way.
  for (const k of ['WebSocket', 'EventSource']) {
    const own = k === 'WebSocket' ? 'ws:' : 'http:';
    window[k] = new Proxy(window[k], {
      construct: (T, [url, ...more], N) => Reflect.construct(T, [route(String(url).replace(/^ws:/, 'http:')).replace(/^http:/, own), ...more], N),
    });
  }
  const failed = (method, url, why) => report('request', `${method} ${url}: ${why}`);
  const ask = window.fetch;
  window.fetch = async function (input, init) {
    const rq = input instanceof Request, url = rq ? input.url : String(input), method = init?.method || (rq ? input.method : 'GET');
    const way = route(url);
    if (way !== url && !(rq && input.body)) input = rq ? new Request(way, input) : way;
    try {
      const r = await ask.call(window, input, init);
      if (r.status >= 400) failed(method, url, r.status);
      return r;
    } catch (e) {
      if (e?.name !== 'AbortError') failed(method, url, e?.message);
      throw e;
    }
  };
  const open = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (method, url, ...rest) {
    this.addEventListener('load', () => this.status >= 400 && failed(method, url, this.status), { once: true });
    this.addEventListener('error', () => failed(method, url, 'failed'), { once: true });
    return open.call(this, method, route(String(url)), ...rest);
  };

  // ---------- as in a window of its own ----------

  // In a frame, browsers keep only cookies that say they are meant for it.
  const jar = Object.getOwnPropertyDescriptor(Document.prototype, 'cookie');
  Object.defineProperty(document, 'cookie', {
    configurable: true,
    get: () => jar.get.call(document),
    set: v => jar.set.call(document, String(v).replace(/;\s*(samesite|secure|partitioned|domain)\b[^;]*/gi, '') + '; SameSite=None; Secure; Partitioned'),
  });
  // It would keep showing old files.
  if (!server) delete Navigator.prototype.serviceWorker;
  // Other websites open in the user's own browser, because many refuse to be shown in a frame.
  addEventListener('click', e => {
    const a = e.composedPath().find(x => x.localName === 'a' && x.href);
    if (!a || !e.isTrusted || a.hasAttribute('download') || !/^https?:$/.test(a.protocol)) return;
    if (a.origin !== location.origin) {
      const inside = route(a.href);
      if (inside.startsWith(location.origin)) a.href = inside;
      else {
        e.preventDefault();
        return say('open', { url: a.href });
      }
    }
    if (a.target && a.target !== '_self') a.target = '_self';
  }, true);

  // ---------- pointing at something ----------

  let host, frame, tag, at, sheet;
  const deepest = (x, y) => {
    let e = document.elementFromPoint(x, y);
    while (e?.shadowRoot) {
      const inner = e.shadowRoot.elementFromPoint(x, y);
      if (!inner || inner === e) break;
      e = inner;
    }
    return e;
  };
  const plainClasses = e => [...e.classList].filter(c => /^[a-z][\w-]*$/i.test(c)).slice(0, 2);
  const nameOf = e => e.localName + (e.id ? '#' + e.id : plainClasses(e).map(c => '.' + c).join(''));

  function outline() {
    const e = at && deepest(...at);
    if (!e) return;
    const r = e.getBoundingClientRect();
    Object.assign(frame.style, { transform: `translate(${r.x}px, ${r.y}px)`, width: r.width + 'px', height: r.height + 'px' });
    tag.textContent = `${nameOf(e)}  ${Math.round(r.width)}×${Math.round(r.height)}`;
    const below = r.bottom + 26 < innerHeight ? r.bottom + 4 : Math.max(4, r.y - 26);
    tag.style.transform = `translate(${Math.max(4, Math.min(r.x, innerWidth - tag.offsetWidth - 4))}px, ${below}px)`;
  }

  /** Shortest address of an element that fits only this one. */
  function selector(e) {
    const only = s => {
      try {
        return e.getRootNode().querySelectorAll(s).length === 1;
      } catch {
        return false;
      }
    };
    let path = '';
    for (let x = e; x?.localName; x = x.parentElement) {
      if (x.id && /^[a-z][\w-]*$/i.test(x.id)) return `#${x.id}${path && ' > ' + path}`;
      let own = x.localName + plainClasses(x).map(c => '.' + c).join('');
      const same = [...(x.parentElement?.children || [])].filter(y => y.localName === x.localName);
      if (same.length > 1 && !only(own + (path && ' > ' + path))) own += `:nth-of-type(${same.indexOf(x) + 1})`;
      path = own + (path && ' > ' + path);
      if (only(path)) return path;
    }
    return path;
  }

  /** File and component an element comes from, if the framework says so while developing. */
  function source(e) {
    const local = f => plain(f).replace(/^\/?(@fs)?/, '').replace(/\?.*$/, '');
    for (; e; e = e.parentElement) {
      const vue = e.__vueParentComponent?.type?.__file, svelte = e.__svelte_meta?.loc, astro = e.getAttribute('data-astro-source-file');
      if (vue) return vue;
      if (svelte) return `${svelte.file}:${svelte.line}`;
      if (astro) return `${astro}:${e.getAttribute('data-astro-source-loc') || ''}`;
      const key = Object.keys(e).find(k => k.startsWith('__reactFiber$'));
      if (!key) continue;
      const names = [];
      let file = '';
      for (let f = e[key]; f && names.length < 3; f = f._debugOwner || f.return) {
        const s = f._debugSource;
        // Newer versions of React keep the place as a stack that begins inside React itself.
        const calls = [...(f._debugStack?.stack || '').matchAll(/(https?:[^\s()]+?\.[jt]sx?)(?=[?:)])/g)].map(m => m[1]);
        if (!file) file = s ? `${s.fileName}:${s.lineNumber}` : local(calls.find(c => !/node_modules|chunk/.test(c)) || '');
        const n = typeof f.type === 'function' && (f.type.displayName || f.type.name);
        if (n && n.length > 1 && !names.includes(n)) names.push(n);
      }
      const parts = names.length ? 'React component ' + names.reverse().join(' > ') : '';
      return [file, parts].filter(Boolean).join(', ');
    }
    return '';
  }

  function markup(e) {
    const c = e.cloneNode(true);
    for (const x of [c, ...c.querySelectorAll('*')]) for (const a of [...x.attributes]) if (a.value.length > 160) x.setAttribute(a.name, a.value.slice(0, 60) + '…');
    const all = c.outerHTML.replace(/\s*\n\s*/g, ' ');
    if (all.length < 700) return all;
    c.replaceChildren('…');
    return c.outerHTML.slice(0, 500);
  }

  function styles(e) {
    const c = getComputedStyle(e), out = [`font: ${c.fontWeight} ${c.fontSize}/${c.lineHeight} ${c.fontFamily.split(',')[0]}`, `color: ${c.color}`];
    const unlike = { 'background-color': 'rgba(0, 0, 0, 0)', padding: '0px', margin: '0px', 'border-radius': '0px', gap: 'normal', position: 'static' };
    for (const k in unlike) if (c.getPropertyValue(k) !== unlike[k]) out.push(`${k}: ${c.getPropertyValue(k)}`);
    return out.concat(`display: ${c.display}`).join('; ');
  }

  /** What a canvas shows, with a ring around the point. Nothing if it cannot be read. */
  const picture = (e, x, y) => new Promise(done => {
    // The page draws in a frame callback it asked for earlier, so this one runs right after it. Later,
    // WebGL has already thrown the picture away.
    requestAnimationFrame(() => {
      try {
        const w = Math.min(1200, e.width), h = Math.round(w * e.height / e.width), c = document.createElement('canvas');
        Object.assign(c, { width: w, height: h });
        const g = c.getContext('2d', { willReadFrequently: true });
        g.drawImage(e, 0, 0, w, h);
        if (!g.getImageData(0, 0, w, h).data.some((v, i) => i % 4 === 3 && v)) return done('');
        g.globalCompositeOperation = 'destination-over';
        let back = e;
        while (back && /^rgba\(.*, 0\)$/.test(getComputedStyle(back).backgroundColor)) back = back.parentElement;
        g.fillStyle = back ? getComputedStyle(back).backgroundColor : '#fff';
        g.fillRect(0, 0, w, h);
        g.globalCompositeOperation = 'source-over';
        for (const [colour, width] of [['#fff', 6], ['#f00', 3]]) {
          g.beginPath();
          g.arc(x * w, y * h, 22, 0, 7);
          Object.assign(g, { strokeStyle: colour, lineWidth: width });
          g.stroke();
        }
        done(c.toDataURL('image/jpeg', 0.82));
      } catch {
        done('');
      }
    });
  });

  async function pick(x, y) {
    const e = deepest(x, y);
    if (!e) return stop(true);
    const r = e.getBoundingClientRect(), round = Math.round;
    const found = {
      name: nameOf(e), selector: selector(e), html: markup(e), styles: styles(e), source: source(e),
      text: (e.innerText || e.getAttribute('aria-label') || e.alt || '').trim().replace(/\s+/g, ' ').slice(0, 80),
      rect: [r.x, r.y, r.width, r.height].map(round), view: [innerWidth, innerHeight],
      path: location.pathname + location.search + location.hash,
    };
    if (e.localName === 'canvas') {
      const [px, py] = [(x - r.x) / r.width, (y - r.y) / r.height];
      found.point = [round(x - r.x), round(y - r.y), round(px * 100), round(py * 100)];
      found.picture = await picture(e, px, py);
    }
    say('picked', { found });
  }

  const block = e => {
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  const HELD = ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'touchstart', 'touchend', 'click', 'dblclick', 'auxclick', 'contextmenu'];
  const hold = on => {
    for (const t of HELD) (on ? addEventListener : removeEventListener)(t, block, { capture: true, passive: false });
  };
  const move = e => {
    at = [e.clientX, e.clientY];
    outline();
  };
  const down = e => {
    block(e);
    stop();
    // The rest of this click must not reach the page either.
    hold(true);
    addEventListener('click', () => setTimeout(hold, 0, false), { capture: true, once: true });
    setTimeout(hold, 2000, false);
    pick(e.clientX, e.clientY);
  };
  const keys = e => {
    if (e.key !== 'Escape') return;
    block(e);
    stop(true);
  };

  function start() {
    if (host) return;
    host = document.createElement('div');
    host.style.cssText = 'all: initial; position: fixed; inset: 0; width: 100%; height: 100%; margin: 0; padding: 0; border: 0; background: none; overflow: hidden; pointer-events: none; z-index: 2147483647';
    const root = host.attachShadow({ mode: 'closed' });
    frame = document.createElement('i');
    frame.style.cssText = 'position: absolute; left: 0; top: 0; box-sizing: border-box; border: 2px solid #2f7bf6; background: rgb(47 123 246 / .12)';
    tag = document.createElement('span');
    tag.style.cssText = 'position: absolute; left: 0; top: 0; padding: 3px 7px; border-radius: 5px; background: #2f7bf6; color: #fff; font: 500 12px/16px system-ui; white-space: pre';
    root.append(frame, tag);
    document.documentElement.append(host);
    // Above open dialogs too.
    if (host.showPopover) {
      host.popover = 'manual';
      host.showPopover();
    }
    sheet = new CSSStyleSheet();
    sheet.replaceSync('* { cursor: crosshair !important }');
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    addEventListener('pointermove', move, true);
    addEventListener('scroll', outline, true);
    addEventListener('keydown', keys, true);
    addEventListener('pointerdown', down, true);
    hold(true);
  }

  function stop(tell) {
    if (!host) return;
    host.remove();
    host = at = null;
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter(s => s !== sheet);
    removeEventListener('pointermove', move, true);
    removeEventListener('scroll', outline, true);
    removeEventListener('keydown', keys, true);
    removeEventListener('pointerdown', down, true);
    hold(false);
    if (tell) say('picked', {});
  }

  // ---------- wishes of the window ----------

  addEventListener('message', e => {
    if (e.source !== parent || e.origin !== to || !e.data?.rcode) return;
    e.stopImmediatePropagation();
    const { rcode } = e.data;
    if (rcode === 'reload') location.reload();
    if (rcode === 'pick') e.data.on ? start() : stop();
    // Development servers replace changed parts themselves. Others need the page to load again.
    const hot = /@vite|webpack|turbopack|_next|_nuxt|hot-update|livereload|browser-sync|parcel/;
    if (rcode === 'changed' && !performance.getEntriesByType('resource').some(r => hot.test(r.name))) location.reload();
  }, true);
})();
