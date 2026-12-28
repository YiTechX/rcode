// Connecting a model: pick a service, paste its key, pick a model. The first screen and the settings
// both use it.
import { api } from './api.js';
import { h, icon, onEnter, segments } from './dom.js';
import { guard } from './dialogs.js';
import { L, money, short } from './i18n.js';
import { S, saveConfig } from './state.js';
import { cleanKey, glyph, LOCAL, looksLikeKey, MORE, otherOf, rank, serviceOf, SERVICES } from './services.js';

const link = address => h('a', { href: 'https://' + address, target: '_blank', rel: 'noreferrer' }, address);
const OWN = { name: '', own: true, vision: false, context: 128_000 };

/** From a long list only the first ones go into the menu of the composer. The settings can add more. */
const MENU = 40, FEW = 24;

/** `done` is called once a model is connected, `cancel` when someone changes their mind. */
export function connector({ first = false, done, cancel }) {
  const root = h('div.connect', { class: first && 'first' });
  const heading = (...text) => h(first ? 'h1' : 'h2', text);
  /** What `/providers/found` has seen on this computer. */
  let found = { local: [], keys: [] };
  /** Counts requests, so that a late answer to an old one is ignored. */
  let asked = 0;

  const keyOf = s => s.url && found.keys.find(k => new URL(s.url).host === k.host);
  const runs = s => found.local.some(l => l.base_url === s.url);

  // ---------- the services ----------

  /** `key` was pasted already, but its look does not say where it belongs. */
  function choose(key) {
    asked++;
    root.dataset.view = 'choose';
    const about = s => (s.local ? (runs(s) ? L('çalışıyor', 'running') : L('bilgisayarında', 'on your computer')) : keyOf(s) ? L('anahtar hazır', 'key found') : s.free && L('ücretsiz başlar', 'free to start'));
    const button = s => h('button', { onclick: () => form(s, key) }, glyph(s.mark), h('span', s.name), h('small', about(s)));
    root.replaceChildren(
      heading(key ? L('Bu anahtar hangi hizmetin?', 'Which service is this key for?') : L('Modelini bağla', 'Connect a model')),
      h('p.lead', L('RCode seçtiğin yapay zekâ ile çalışır. Hangisini kullanacaksın?', 'RCode works with the AI you choose. Which one do you want to use?')),
      h('div.services', { style: 'margin-top: 24px' }, SERVICES.map(button), !key && LOCAL.map(button),
        h('button.wide', { onclick: () => form(OWN, key) }, icon('link'), h('span', L('Başka bir adres', 'Another address')), h('small', L('OpenAI uyumlu her hizmet', 'any OpenAI-compatible service')))),
      h('p.hint', L('Anahtarın bu bilgisayarda kalır ve yalnızca seçtiğin hizmete gider.', 'Your key stays on this computer and is only sent to the service you choose.')),
      cancel ? h('div.go', h('button.btn', { onclick: cancel }, L('Vazgeç', 'Cancel'))) : '');
  }

  // ---------- one service ----------

  function form(s, pasted = '') {
    root.dataset.view = 'form';
    const ready = keyOf(s), field = attrs => h('input.input', { spellcheck: 'false', autocomplete: 'off', ...attrs });
    let kind = s.kind || 'openai', address = s.url, models = [], info = {}, chosen = '';

    // Not a password field: browsers would offer to save it, and some refuse to paste into one.
    const key = field({ class: 'dots', 'aria-label': L('API anahtarı', 'API key'), placeholder: ready ? L(`${ready.name} kullanılıyor (…${ready.hint})`, `Using ${ready.name} (…${ready.hint})`) : L('Anahtarı buraya yapıştır', 'Paste the key here'), value: pasted });
    const url = field({ 'aria-label': L('Adres', 'Address'), placeholder: 'https://api.example.com/v1' });
    const show = h('button', { onclick: () => (show.textContent = key.classList.toggle('dots') ? L('Göster', 'Show') : L('Gizle', 'Hide')) }, L('Göster', 'Show'));
    const status = h('div.status', { role: 'status', hidden: true });
    const say = (sign, text, bad) => {
      status.hidden = !text;
      status.className = 'status' + (bad ? ' bad' : '');
      status.replaceChildren(sign, h('span', text));
    };
    const provider = () => ({
      name: s.name, kind, base_url: s.own ? url.value : address, vision: s.vision, context: s.context,
      api_key: cleanKey(key.value) || (ready ? 'env:' + ready.name : ''),
    });

    // Of no use any more once the key works.
    const help = s.keys && h('div', h('p.lead', L('Anahtarın yok mu? Buradan alabilirsin: ', 'No key yet? Get one here: '), link(s.keys)), h('p.lead', s.cost));

    // Finds the models. A key that is wrong shows here.
    const list = h('div.part', { hidden: true }), go = h('div.go', { hidden: true });
    async function connect() {
      const n = ++asked, p = provider();
      if (s.own ? !url.value.trim() : !s.local && !p.api_key) return;
      list.hidden = go.hidden = true;
      if (help) help.hidden = false;
      say(h('i.spin'), L('Bağlanılıyor', 'Connecting'));
      try {
        const r = await api('/providers/test', p);
        if (n !== asked) return;
        [address, info, models] = [r.base_url, r.info, rank(s, r.models)];
        if (s.own) url.value = address;
        say(icon('check'), models.length ? L(`Bağlandı, ${models.length} model var`, `Connected, ${models.length} models`) : L('Bağlandı', 'Connected'));
        drawModels();
      } catch (e) {
        if (n === asked) say(icon('warn'), e.message, true);
      }
    }

    function drawModels() {
      list.hidden = go.hidden = false;
      if (help) help.hidden = true;
      const find = field({ placeholder: L('Ara veya model adını yaz', 'Search, or type a model name'), 'aria-label': L('Model ara', 'Search models') }), rows = h('div');
      const cost = m => (info[m]?.input ? `${money(info[m].input)} / ${money(info[m].output)}` : info[m]?.context ? short(info[m].context) : '');
      const row = (m, text = m) => h('button.item', { 'aria-pressed': String(m === chosen), onclick: () => (chosen = m, draw()) }, m === chosen ? icon('check', 's tick') : h('i'), h('span.cut', text), h('small', cost(m)));
      const draw = () => {
        const q = find.value.trim(), hits = models.filter(m => m.toLowerCase().includes(q.toLowerCase())).slice(0, 150);
        rows.replaceChildren(...hits.map(m => row(m)), ...(q && !hits.includes(q) ? [row(q, L(`“${q}” adlı modeli kullan`, `Use the model “${q}”`))] : []));
        start.disabled = !chosen;
      };
      chosen = models[0] || '';
      find.oninput = draw;
      list.replaceChildren(...[h('span', L('Model', 'Model')), h('div.pick-model', (models.length > 7 || !models.length) && find, rows), s.id === 'ollama' && h('small', L('Ollama kısa bir bağlamla başlar. Ayarlarından bağlam uzunluğunu en az 32 bin yap, yoksa model dosyaları unutur.', 'Ollama starts with a short context. Set the context length to at least 32k in its settings, or the model forgets the files.'))].filter(Boolean));
      draw();
    }

    // One small request shows what a list of models does not: credit, limits and access.
    const start = h('button.btn.main', { onclick: guard(attempt) }, first ? L('Başla', 'Start') : L('Ekle', 'Add'));
    const skip = h('button.btn', { hidden: true, onclick: guard(save) });
    go.append(skip, start);
    async function attempt() {
      const n = ++asked, slow = setTimeout(() => offer(L('Beklemeden geç', 'Do not wait')), 7000);
      const offer = text => (skip.textContent = text, (skip.hidden = false));
      start.disabled = true;
      skip.hidden = true;
      say(h('i.spin'), L(`${chosen} deneniyor`, `Trying ${chosen}`));
      try {
        await api('/providers/try', { ...provider(), base_url: address, model: chosen });
        if (n === asked) await save();
      } catch (e) {
        if (n !== asked) return;
        say(icon('warn'), e.message, true);
        offer(L('Yine de ekle', 'Add anyway'));
      } finally {
        clearTimeout(slow);
        start.disabled = false;
      }
    }

    async function save() {
      asked++;
      const kept = [chosen, ...(models.length > MENU ? models.slice(0, FEW) : models).filter(m => m !== chosen)];
      const { id, config } = await api('/providers', { ...provider(), base_url: address, models: kept, info: Object.fromEntries(kept.filter(m => info[m]).map(m => [m, info[m]])) });
      S.cfg = config;
      await saveConfig({ provider: id, model: chosen });
      done();
    }

    // A key of another service moves the form over to that one, so that it is never sent to the wrong place.
    const typed = () => {
      const k = cleanKey(key.value), other = !s.own && !s.like?.test(k) && serviceOf(k);
      if (other && other !== s) return form(other, k);
      if (looksLikeKey(k) || s.own) connect();
    };
    key.onpaste = () => setTimeout(typed);
    onEnter(key, connect);
    onEnter(url, () => (key.value ? connect() : key.focus()));
    url.onpaste = () => setTimeout(() => {
      if (key.value) connect();
    });

    const secret = h('label.part', h('span', L('API anahtarı', 'API key')), h('span.secret', key, show));
    const parts = s.local ? [local(s, connect)] : s.own ? [
      h('label.part', h('span', L('Adres', 'Address')), url),
      h('div.quick', MORE.map(([name, at]) => h('button', { onclick: () => (url.value = at, key.focus()) }, name))),
      secret,
      h('div.part', segments([['openai', L('OpenAI uyumlu', 'OpenAI compatible')], ['anthropic', L('Anthropic uyumlu', 'Anthropic compatible')]], kind, k => (kind = k, key.value && connect()))),
    ] : [secret, help];
    root.replaceChildren(
      h('div', h('button.back', { onclick: () => choose() }, icon('turn', 's'), L('Geri', 'Back'))),
      heading(h('span.name', s.mark && glyph(s.mark), s.name || L('Başka bir adres', 'Another address'))),
      ...parts, status, list, go);
    if (s.own && pasted) {
      const known = otherOf(pasted);
      if (known) url.value = known[1];
    }
    (s.own && !url.value ? url : key).focus?.({ focusVisible: false });
    if (pasted || ready) connect();
  }

  /** Says what a program on this computer still needs, and connects as soon as it can be used. */
  function local(s, connect) {
    const note = h('p.lead');
    const look = guard(async () => {
      found = await api('/providers/found');
      if (!note.isConnected) return;
      const server = found.local.find(l => l.base_url === s.url);
      note.replaceChildren(...(!server ? [L(`${s.name} çalışmıyor. Kurulu değilse şuradan indir, sonra aç: `, `${s.name} is not running. If it is not installed, get it here, then open it: `), link(s.get)]
        : !server.models.length ? [L(`${s.name} çalışıyor ama içinde model yok. Araç kullanabilen bir model indir.`, `${s.name} is running but has no model yet. Download one that can use tools.`)]
          : [L('Bilgisayarında çalışır: anahtar gerekmez, kodun dışarı çıkmaz.', 'Runs on your computer: no key needed, and your code stays with you.')]));
      server?.models.length ? connect() : setTimeout(look, 2500);
    });
    look();
    return note;
  }

  // ---------- a key pasted anywhere ----------

  addEventListener('paste', function paste(e) {
    if (!root.isConnected) return removeEventListener('paste', paste);
    if (e.target.closest?.('input, textarea')) return;
    const key = cleanKey(e.clipboardData.getData('text'));
    if (!looksLikeKey(key)) return;
    e.preventDefault();
    const s = serviceOf(key) || (otherOf(key) && OWN);
    s ? form(s, key) : choose(key);
  });

  choose();
  guard(async () => {
    found = await api('/providers/found');
    if (root.dataset.view === 'choose') choose();
  })();
  return root;
}
