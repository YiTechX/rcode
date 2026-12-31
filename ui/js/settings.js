// The settings window.
import { api } from './api.js';
import { $, baseName, h, icon, iconButton, onEnter, segments, toggle } from './dom.js';
import { cancel, confirm, guard, menu, overlay, sheet, toast } from './dialogs.js';
import { L, short } from './i18n.js';
import { current, emit, home, MODES, modeIcon, price, project, S, saveConfig, saveProject } from './state.js';
import { loadCommands } from './commands.js';
import { drawUpdate } from './update.js';
import { phonePage } from './phone.js';
import { refreshLook } from './look.js';
import { PETS, drawPet, picture } from './pet.js';
import { connector } from './connect.js';
import { cleanKey, glyph, serviceAt } from './services.js';
import { markdown } from './markdown.js';
import { usagePage } from './usage.js';

// ---------- pieces ----------

/** One line of a group: a name, a short explanation, and a control. */
const line = (label, about, ...control) => h('div.setting', h('div.grow', h('span', label), about && h('small', about)), control);
const group = (...rows) => h('div.group-box', rows);
const field = (label, control, about) => h('label.field', h('span', label), control, about && h('small', about));

function number(key, min, max) {
  return h('input.input.short', {
    type: 'number', min, max, value: S.cfg[key], 'aria-label': key,
    onchange: guard(async e => {
      const v = Math.min(max, Math.max(min, Math.round(+e.target.value) || min));
      e.target.value = v;
      await saveConfig({ [key]: v });
    }),
  });
}

const flag = (key, label) => toggle(S.cfg[key], guard(v => saveConfig({ [key]: v })), label);
const choice = (key, options) => segments(options, S.cfg[key], guard(v => saveConfig({ [key]: v })));

/** Text that saves itself when the field is left. */
const text = (value, save, attrs = {}) => h(attrs.rows ? 'textarea.input' : 'input.input', { value, spellcheck: 'false', onchange: guard(e => save(e.target.value.trim())), ...attrs });

/** Button that picks a model from all providers. */
function modelPicker(value, none, save) {
  const label = ([, m]) => (m ? m.split('/').pop() : none);
  const b = h('button.chip.pick', h('span.cut', label(value)), icon('down', 's'));
  b.onclick = () => menu(b, [
    { label: none, on: !value[1], run: () => pick(['', '']) }, '-',
    ...S.cfg.providers.flatMap(p => [p.name, ...p.models.map(m => ({ label: m, on: p.id === value[0] && m === value[1], run: () => pick([p.id, m]) }))]),
  ], { width: 340, right: true });
  const pick = async v => {
    await save(v);
    value = v;
    b.firstChild.textContent = label(v);
  };
  return b;
}

// ---------- provider form ----------

/** Form for a provider that is connected already. New ones are added in connect.js. */
function providerForm(p, back) {
  const models = new Set(p.models), input = (value, attrs) => h('input.input', { value, spellcheck: 'false', autocomplete: 'off', ...attrs });
  let { kind, vision, info } = p, all = [...p.models];
  const name = input(p.name), url = input(p.base_url), context = input(p.context, { type: 'number', min: 4000 });
  const key = input('', { style: '-webkit-text-security: disc', placeholder: p.has_key ? L(`Kayıtlı anahtar kullanılıyor (…${p.key_hint})`, `Using the saved key (…${p.key_hint})`) : L('Gerekmiyor', 'Not needed') });
  const message = h('p.message', { hidden: true, role: 'status' });
  const say = (text, bad) => {
    message.hidden = !text;
    message.className = 'message' + (bad ? ' bad' : '');
    message.textContent = text;
  };
  const values = () => ({
    id: p.id, name: name.value.trim(), kind, base_url: url.value.trim(), api_key: cleanKey(key.value), vision, context: Math.max(4000, +context.value || 128_000),
    models: all.filter(m => models.has(m)), info: Object.fromEntries(Object.entries(info || {}).filter(([m]) => models.has(m))),
  });

  const find = input('', { placeholder: L('Model ara veya adını yaz', 'Search, or type a model name') });
  const list = h('div.mlist'), title = h('span');
  const count = () => (title.textContent = L(`Modeller (${models.size} seçili)`, `Models (${models.size} selected)`));
  const draw = () => {
    const q = find.value.trim(), hits = all.filter(m => m.toLowerCase().includes(q.toLowerCase())).slice(0, 300);
    const add = () => {
      all.unshift(q);
      models.add(q);
      find.value = '';
      draw();
    };
    list.replaceChildren(
      ...hits.map(m => h('label.item', h('input', { type: 'checkbox', checked: models.has(m), onchange: e => (e.target.checked ? models.add(m) : models.delete(m), count()) }), h('span.cut.grow', m), h('small', info?.[m]?.context ? short(info[m].context) : ''))),
      q && !all.includes(q) ? h('button.item', { onclick: add }, icon('plus'), h('span.cut', L(`“${q}” modelini ekle`, `Add “${q}”`))) : '');
    count();
  };
  find.oninput = draw;
  draw();

  const refresh = guard(async e => {
    const b = e.currentTarget;
    b.disabled = true;
    say(L('Bağlanılıyor', 'Connecting'));
    try {
      const r = await api('/providers/test', values());
      [info, all] = [{ ...info, ...r.info }, [...new Set([...models, ...r.models])]];
      say(L(`Bağlandı, ${r.models.length} model var`, `Connected, ${r.models.length} models`));
      draw();
    } catch (e) {
      say(e.message, true);
    } finally {
      b.disabled = false;
    }
  });
  const save = guard(async () => {
    if (!models.size) return say(L('En az bir model seç.', 'Pick at least one model.'), true);
    S.cfg = (await api('/providers', values())).config;
    emit('config');
    back();
  });
  const remove = guard(async () => {
    if (!(await confirm(L(`${p.name} kaldırılsın mı?`, `Remove ${p.name}?`), L('Kayıtlı anahtar da silinir.', 'The saved key is deleted too.'), L('Kaldır', 'Remove'), 'bad'))) return;
    S.cfg = await api('/providers/' + p.id, null, 'DELETE');
    emit('config');
    back();
  });

  return h('div.pform',
    h('div.duo', field(L('Ad', 'Name'), name), field(L('API anahtarı', 'API key'), key)),
    h('div.field', title, find, list), message,
    h('details', h('summary', L('Gelişmiş', 'Advanced')),
      field(L('Adres', 'Address'), url),
      h('div.field', h('span', L('Tür', 'Kind')), segments([['openai', L('OpenAI uyumlu', 'OpenAI compatible')], ['anthropic', L('Anthropic uyumlu', 'Anthropic compatible')]], kind, v => (kind = v))),
      field(L('Bağlam penceresi', 'Context window'), context, L('Hizmet bildirmezse bu değer kullanılır.', 'Used if the service does not report one.')),
      h('div.field.side', h('span.grow', L('Modeller görüntü görebilir', 'The models can see pictures')), toggle(vision, v => (vision = v), L('Görüntü desteği', 'Picture support')))),
    h('div.acts', h('button.btn.bad.left', { onclick: remove }, L('Kaldır', 'Remove')), h('button.btn', { onclick: refresh }, L('Listeyi yenile', 'Refresh the list')), h('button.btn', { onclick: back }, L('Geri', 'Back')), h('button.btn.main', { onclick: save }, L('Kaydet', 'Save'))));
}

// ---------- pages ----------

/** Skills made for other agents have the same format, so any public repository will do. */
function fromGithub() {
  const link = h('input.input', { placeholder: 'github.com/anthropics/skills', 'aria-label': 'GitHub', spellcheck: 'false' });
  const found = h('div.stack');
  const find = guard(async () => {
    found.replaceChildren(h('p.hint', L('Bakılıyor…', 'Looking…')));
    let all;
    try {
      all = await api('/skills/offered', { link: link.value });
    } catch (e) {
      return found.replaceChildren(h('div.status.bad', e.message));
    }
    found.replaceChildren(group(...all.map(s => {
      const add = h('button.btn.small', { disabled: s.there, onclick: guard(async () => {
        add.disabled = true;
        try {
          await api('/skills/install', { link: link.value, path: s.path });
          add.textContent = L('Eklendi', 'Added');
          loadCommands(true);
        } catch (e) {
          add.disabled = false;
          throw e;
        }
      }) }, s.there ? L('Var', 'There') : L('Ekle', 'Add'));
      return h('div.setting', h('div.grow', h('span', s.name), h('small', s.about)), add);
    })));
  });
  onEnter(link, find);
  body.replaceChildren(h('h2', L('GitHub’dan ekle', 'Add from GitHub')),
    h('div.acts', link, h('button.btn.main', { onclick: find }, L('Bul', 'Find')), h('button.btn', { onclick: () => show('skills') }, L('Geri', 'Back'))),
    h('p.hint', L('Bir deponun veya tek bir becerinin linkini yapıştır. Ajan becerinin yazdıklarına uyar ve içindeki programları çalıştırabilir; yalnızca güvendiğin kişilerinkini ekle.', 'Paste the link of a repository or of one skill. The agent follows what a skill says and may run the programs in it, so only add those of people you trust.')),
    found);
  link.focus();
}

let page, nav, body;

const PAGES = {
  providers: ['key', L('Sağlayıcılar', 'Providers'), () => {
    const back = () => show('providers');
    const add = () => body.replaceChildren(connector({ done: back, cancel: S.cfg.providers.length && back }));
    if (!S.cfg.providers.length) return add();
    const edit = p => body.replaceChildren(h('h2', p.name), providerForm(p, back));
    const row = p => {
      const s = serviceAt(p.base_url), n = p.models.length;
      return h('button.setting', { onclick: () => edit(p) }, s ? glyph(s.mark) : icon('link'), h('div.grow', h('span', p.name), h('small.cut', p.base_url.replace(/^https?:\/\//, ''))), h('span.faint', L(`${n} model`, `${n} ${n === 1 ? 'model' : 'models'}`)), icon('turn', 's'));
    };
    return [
      group(...S.cfg.providers.map(row)),
      h('button.btn', { onclick: add }, L('Sağlayıcı ekle', 'Add a provider')),
      h('p.hint', L('Anahtarlar bu bilgisayarda, yalnızca senin okuyabildiğin bir dosyada durur ve yalnızca kendi hizmetine gönderilir.', 'Keys are kept on this computer in a file only you can read, and are sent to their own service only.')),
    ];
  }],

  models: ['chip', L('Model', 'Model'), () => [
    group(
      line(L('Yeni görevlerin modeli', 'Model for new tasks'), '', modelPicker([S.cfg.provider, S.cfg.model], L('Seçilmedi', 'Not chosen'), ([provider, model]) => saveConfig({ provider, model }))),
      line(L('Yardımcı model', 'Helper model'), L('Araştırma, özet ve kayıt mesajları için. Ucuz bir model yeter.', 'For exploring, summaries and commit messages. A cheap model is enough.'), modelPicker(S.cfg.helper, L('Görevin modeli', 'Same as the task'), helper => saveConfig({ helper }))),
      line(L('Yedek model', 'Fallback model'), L('Seçilen model yanıt vermezse görev bununla sürer.', 'Takes over when the chosen model does not answer.'), modelPicker(S.cfg.fallback, L('Yok', 'None'), fallback => saveConfig({ fallback })))),
    group(
      line(L('Düşünme düzeyi', 'Thinking'), L('Yükseği zor işlerde daha iyi, ama yavaş ve pahalı.', 'High is better for hard work, but slower and more expensive.'), choice('effort', [['', L('Otomatik', 'Auto')], ['low', L('Düşük', 'Low')], ['medium', L('Orta', 'Medium')], ['high', L('Yüksek', 'High')]])),
      line(L('Belirteç tasarrufu', 'Save tokens'), L('Eski araç çıktılarını kısaltır, uzun konuşmaları erken özetler.', 'Shortens old tool output and summarises long conversations early.'), flag('saver', L('Belirteç tasarrufu', 'Save tokens'))),
      line(L('Adım sınırı', 'Step limit'), L('Model bir mesaj için en fazla bu kadar kez çağrılır.', 'The model is called at most this often per message.'), number('max_steps', 1, 1000)),
      line(L('Harcama sınırı', 'Spending limit'), L('Bir mesaj bu kadar dolar harcayınca durur ve sana sorar. Fiyatı bilinen modellerde işler.', 'Stops and asks you once a message has spent this many dollars. Works for models with a known price.'), h('input.input.short', { type: 'number', min: 0, step: 'any', value: S.cfg.max_cost || '', placeholder: L('Yok', 'None'), 'aria-label': L('Harcama sınırı', 'Spending limit'), onchange: guard(e => saveConfig({ max_cost: Math.max(0, +e.target.value || 0) })) })),
      line(L('Yanıt sınırı', 'Answer limit'), L('Tek yanıttaki en fazla belirteç.', 'Most tokens in a single answer.'), number('max_tokens', 500, 1_000_000))),
    field(L('Kişisel talimatlar', 'Personal instructions'), text(S.cfg.instructions, instructions => saveConfig({ instructions }), { rows: 4, placeholder: L('Her projede geçerli olur. Örneğin: Açıklamaları kısa tut.', 'Apply to every project. For example: Keep explanations short.') })),
  ]],

  permissions: ['safe', L('İzinler', 'Permissions'), () => {
    const modes = h('div.group-box');
    const draw = () => modes.replaceChildren(...Object.entries(MODES).map(([k, [name, about]]) => h('button.setting', {
      onclick: guard(async () => {
        await saveConfig({ mode: k });
        draw();
      }),
    }, modeIcon(k), h('div.grow', h('span', name), h('small', about)), S.cfg.mode === k && icon('check', 'tick'))));
    draw();
    const os = S.info.os;
    const sandbox = S.info.sandbox ? L('Bu bilgisayarda komutlar yalıtılarak çalıştırılabiliyor.', 'Commands can run isolated on this computer.')
      : os === 'windows' ? L('Windows’ta komut yalıtımı yok. Sandbox modunda dosya yazma klasörle sınırlı kalır, her komut için sorulur.', 'Windows has no isolation for commands. In Sandbox mode writing stays limited to the folder, and every command is asked about.')
        : L('Yalıtım için bubblewrap (bwrap) kurulu olmalı. O zamana kadar Sandbox modunda her komut için sorulur.', 'Isolation needs bubblewrap (bwrap). Until it is installed, Sandbox mode asks about every command.');
    return [h('p.lead', L('Yeni görevler bu modla başlar. Mod, yazma alanından her görev için değiştirilebilir.', 'New tasks start in this mode. It can be changed for each task in the message box.')), modes, h('p.hint', sandbox),
      group(line(L('Komut süresi', 'Command time'), L('Bu kadar saniyeden uzun süren komut durdurulur.', 'Commands that take longer than this many seconds are stopped.'), number('command_timeout', 1, 3600)))];
  }],

  project: ['folder', L('Proje', 'Project'), () => {
    const folders = [...new Set([current() && home(current()), S.folder, ...S.info.folders.map(f => f.path), ...Object.keys(S.cfg.projects)].filter(Boolean))];
    if (!folders.length) return h('p.lead', L('Önce bir klasör seç.', 'Choose a folder first.'));
    let ws = folders[0];
    const rest = h('div');
    const draw = () => {
      const p = project(ws), save = patch => saveProject(ws, patch), lines = v => v.split('\n').map(l => l.trim()).filter(Boolean);
      pick.replaceChildren(icon('folder'), h('span.cut', baseName(ws)), icon('down', 's'));
      rest.replaceChildren(
        field(L('Notlar', 'Notes'), text(p.notes, notes => save({ notes }), { rows: 4, placeholder: L('Yeni görevlerde modele verilir. /hatırla ile de eklenir.', 'Given to the model with new tasks. /remember adds to them.') })),
        field(L('Kontrol komutu', 'Check command'), text(p.check, check => save({ check }), { class: 'mono', placeholder: 'npm test' }), L('Dosya değiştiren her görevin sonunda çalışır. Geçmezse çıktısı modele gider ve düzeltmesi istenir.', 'Runs after every task that changed files. If it fails, the model gets the output and is asked to fix it.')),
        h('div.duo',
          field(L('Sormadan çalışsın', 'Run without asking'), text(p.allow.join('\n'), v => save({ allow: lines(v) }), { rows: 4, class: 'mono', placeholder: 'npm test\nnpm run *' }), L('Her satıra bir komut. Sondaki * her devamı kapsar.', 'One command per line. A * at the end stands for anything.')),
          field(L('Hiç çalışmasın', 'Never run'), text(p.deny.join('\n'), v => save({ deny: lines(v) }), { rows: 4, class: 'mono', placeholder: 'git push *' }), L('Tam erişim modunda da geçerlidir.', 'Applies in Full access mode too.'))),
        h('p.hint', L('Bu ayarlar bu bilgisayarda durur, projeye yazılmaz. Ekiple paylaşılacak talimatlar için projeye AGENTS.md ekle.', 'These settings stay on this computer and are not written into the project. For instructions shared with a team, add AGENTS.md to the project.')));
    };
    const pick = h('button.chip.pick', { onclick: () => menu(pick, folders.map(f => ({ icon: 'folder', label: baseName(f), about: f, on: f === ws, run: () => (ws = f, draw()) })), { width: 340 }) });
    draw();
    return [h('div.choose', pick), rest];
  }],

  tools: ['globe', L('Araçlar', 'Tools'), () => {
    const part = (key, label, about) => line(label, about, toggle(!S.cfg.off.includes(key), guard(v => saveConfig({ off: v ? S.cfg.off.filter(k => k !== key) : [...S.cfg.off, key] })), label));
    const search = h('div');
    const draw = () => {
      const kind = S.cfg.search_kind;
      search.replaceChildren(...[
        kind === 'searxng' && field(L('SearXNG adresi', 'SearXNG address'), text(S.cfg.search_url, search_url => saveConfig({ search_url }), { placeholder: 'https://search.example.com' })),
        ['brave', 'tavily'].includes(kind) && field(L('Arama anahtarı', 'Search key'), text('', search_key => search_key && saveConfig({ search_key }), { type: 'password', autocomplete: 'new-password', placeholder: S.cfg.has_search_key ? L('Kayıtlı anahtar kullanılıyor', 'Using the saved key') : L('Anahtarı yapıştır', 'Paste the key') }), kind === 'brave' ? 'api-dashboard.search.brave.com' : 'app.tavily.com'),
      ].filter(Boolean));
    };
    draw();
    return [
      h('p.lead', L('Kapalı araçlar modele hiç gönderilmez, böylece her istek daha az belirteç harcar.', 'Tools that are off are not sent to the model at all, which makes every request cheaper.')),
      group(
        part('browser', L('Tarayıcı', 'Browser'), L('Sayfa açar, tıklar, yazar, ekran görüntüsü alır.', 'Opens pages, clicks, types and takes screenshots.')),
        part('explore', L('Araştırma', 'Explore'), L('Geniş aramaları ayrı bir konuşmada yapar, yalnızca sonucu getirir.', 'Does wide searches in a separate conversation and returns only the result.')),
        part('ask', L('Soru sorma', 'Questions'), L('Kararsız kaldığında seçenek sunar.', 'Offers you a choice when it is unsure.')),
        part('web', L('Web sayfası okuma', 'Reading web pages'), L('Belge ve sayfaları metin olarak okur.', 'Reads documentation and pages as text.'))),
      group(line(L('İnternette arama', 'Web search'), L('Bir arama servisinin anahtarını ister.', 'Needs the key of a search service.'), segments([['', L('Kapalı', 'Off')], ['brave', 'Brave'], ['tavily', 'Tavily'], ['searxng', 'SearXNG']], S.cfg.search_kind, guard(async search_kind => {
        await saveConfig({ search_kind });
        draw();
      })))), search,
      group(line(L('Tarayıcı penceresini göster', 'Show the browser window'), L('Kapalıyken arka planda çalışır. Günlük tarayıcındaki oturumlara erişmez.', 'When off it runs in the background. It has no access to the sign-ins of your own browser.'), toggle(!S.cfg.browser_headless, guard(v => saveConfig({ browser_headless: !v })), L('Tarayıcı penceresini göster', 'Show the browser window')))),
      field(L('Tarayıcının yolu', 'Path of the browser'), text(S.cfg.browser_path, browser_path => saveConfig({ browser_path }), { placeholder: S.info.browser || L('Bulunamadı', 'Not found') }), S.info.browser ? L('Boşsa bulunan tarayıcı kullanılır.', 'If empty, the one that was found is used.') : L('Chrome, Edge veya Chromium bulunamadı. Programın tam yolunu yaz.', 'Chrome, Edge or Chromium was not found. Enter the full path of the program.')),
    ];
  }],

  mcp: ['plug', 'MCP', () => {
    const form = m => body.replaceChildren(h('h2', m ? m.name : L('MCP sunucusu', 'MCP server')), mcpForm(m));
    const flip = m => guard(async enabled => {
      try {
        S.cfg = (await api('/mcp', { old: m.name, name: m.name, command: m.command, env: Object.fromEntries(m.env.map(k => [k, ''])), enabled })).config;
      } finally {
        show('mcp');
      }
    });
    return [
      h('p.lead', L('MCP sunucuları modele yeni araçlar ekler. Açık her sunucunun araç tanımları bütün isteklere girer ve belirteç harcar.', 'MCP servers give the model new tools. The definitions of every server that is on go into every request and cost tokens.')),
      S.cfg.mcp.length > 0 && group(...S.cfg.mcp.map(m => h('div.setting', h('button.grow', { onclick: () => form(m) }, h('span', m.name), h('small.mono.cut', m.command)), toggle(m.enabled, flip(m), m.name)))),
      h('button.btn', { onclick: () => form() }, L('Sunucu ekle', 'Add a server')),
    ];
  }],

  skills: ['book', L('Beceriler', 'Skills'), () => {
    const list = h('div.stack');
    const parts = {
      own: L('Senin', 'Yours'), project: L('Bu projeden', 'From this project'),
      shared: L('Diğer ajanlarınla ortak', 'Shared with your other agents'), builtin: L('Hazır', 'Built in'),
    };
    const flip = name => guard(async on => {
      await saveConfig({ skills_off: on ? S.cfg.skills_off.filter(n => n !== name) : [...S.cfg.skills_off, name] });
      loadCommands(true);
    });
    guard(async () => {
      const all = await api('/skills' + inFolder());
      loadCommands(true);
      list.replaceChildren(...Object.entries(parts).flatMap(([k, title]) => {
        const some = all.filter(s => s.source === k);
        return some.length ? [h('h5', title), group(...some.map(s => h('div.setting', h('button.grow', { onclick: () => openSkill(s.name) }, h('span', s.name), h('small', s.about)), toggle(s.on, flip(s.name), s.name))))] : [];
      }));
    })();
    return [
      h('p.lead', L('Beceri, bir işin nasıl yapılacağını anlatır. Modele önce yalnızca adı gider; iş uyunca tamamını kendisi okur. İstersen /ad yazıp sen başlatırsın.', 'A skill explains how to do one kind of work. The model only gets its name at first and reads the rest when it fits. You can also start one with /name.')),
      list, h('div.acts', h('button.btn', { onclick: () => skillForm() }, L('Beceri yaz', 'Write a skill')), h('button.btn', { onclick: fromGithub }, L('GitHub’dan ekle', 'Add from GitHub'))),
      h('p.hint', L('Projedeki ve ana klasöründeki .agents/skills ve .claude/skills klasörleri kendiliğinden bulunur.', 'Folders called .agents/skills and .claude/skills in the project and in your home folder are found by themselves.')),
    ];
  }],

  phone: ['phone', L('Telefon', 'Phone'), phonePage],

  usage: ['chart', L('Kullanım', 'Usage'), () => {
    const root = h('div.usage');
    guard(usagePage)(root, askPrice);
    return root;
  }],

  look: ['brush', L('Görünüm', 'Appearance'), () => {
    const notify = toggle(S.cfg.notify, guard(async v => {
      if (v && Notification.permission !== 'granted' && (await Notification.requestPermission()) !== 'granted') {
        notify.setAttribute('aria-checked', 'false');
        throw new Error(L('Bildirimlere tarayıcı ayarlarından izin verilmemiş', 'Notifications are blocked in the browser settings'));
      }
      await saveConfig({ notify: v });
    }), L('Bildirim', 'Notifications'));
    return [
      group(
        line(L('Tema', 'Theme'), '', choice('theme', [['dark', L('Koyu', 'Dark')], ['light', L('Açık', 'Light')], ['auto', L('Sistem', 'System')]])),
        line(L('Dil', 'Language'), '', segments([['', L('Sistem', 'System')], ['tr', 'Türkçe'], ['en', 'English']], S.cfg.lang, guard(async lang => {
          await saveConfig({ lang });
          // Every module read its texts while loading.
          location.reload();
        }))),
        line(L('Özel görünüm', 'Own look'), L('“Temayı pembe yap” veya “bana bir evcil hayvan ekle” diye yazman yeter.', 'Just write “make the theme pink” or “add me a pet”.'),
          h('button.btn.small', { onclick: guard(async () => { await api('/look/reset', {}); await refreshLook(); toast(L('Varsayılan görünüme dönüldü', 'Back to the default look')); }) }, L('Sıfırla', 'Reset')))),
      group(h('div.pets', ...['', ...Object.keys(PETS)].map(name => h('button', {
        'aria-pressed': String((S.cfg.pet || '') === name),
        onclick: guard(async e => {
          const chosen = e.currentTarget;
          await saveConfig({ pet: name });
          for (const b of chosen.parentNode.children) b.setAttribute('aria-pressed', String(b === chosen));
          drawPet();
        }),
      }, name ? h('img', { src: picture(name), alt: '', width: 48, height: 48 }) : h('span', { style: 'height:48px;line-height:48px' }, '–'), name ? PETS[name][0] : L('Yok', 'None'))))),
      group(
        line('Discord', L('Profilinde RCode’un ne yaptığını, modeli, plan ilerlemesini ve değişen dosya sayısını gösterir. Dosya adları ve görevin yazıları hiç paylaşılmaz. discord.com/developers adresinde RCode adlı bir uygulama açıp Application ID’sini yapıştır; boşsa kapalıdır.', 'Shows on your profile what RCode is doing, the model, the plan’s progress and how many files changed, never file names or the text of a task. Make an application called RCode at discord.com/developers and paste its Application ID; empty means off.'),
          h('input.input.short.id', { value: S.cfg.discord_app || '', inputMode: 'numeric', placeholder: 'Application ID', 'aria-label': 'Discord Application ID', onchange: guard(async e => saveConfig({ discord_app: e.target.value.replace(/\D/g, '') })) })),
        ...[['doing', L('Ne yaptığı', 'What it is doing')], ['model', 'Model'], ['plan', L('Plan ilerlemesi', 'Plan progress')], ['files', L('Değişen dosya sayısı', 'Changed files')],
          ['tasks', L('Görev sayısı', 'Number of tasks')], ['project', L('Proje klasörünün adı', 'Name of the project folder')], ['time', L('Geçen süre', 'Elapsed time')], ['logo', 'Logo'], ['buttons', L('İndirme ve GitHub düğmeleri', 'Download and GitHub buttons')]]
          .map(([key, label]) => line(label, '', toggle(S.cfg.discord_show.includes(key), guard(on => saveConfig({ discord_show: on ? [...S.cfg.discord_show, key] : S.cfg.discord_show.filter(k => k !== key) })), label)))),
      group(
        line(L('Bildirim', 'Notifications'), L('Pencere arkadayken görev bittiğinde veya onay beklediğinde.', 'When a task ends or waits for you while the window is in the background.'), notify),
        line(L('Ses', 'Sound'), '', flag('sound', L('Ses', 'Sound')))),
      group(line(L('Günlük tarayıcımda aç', 'Open in my everyday browser'), L('Tarayıcın zaten açıksa pencere neredeyse hiç bellek harcamaz. Ama o tarayıcının eklentileri RCode sayfasını görebilir. Bir sonraki açılışta geçerli olur.', 'If your browser is running anyway, the window takes hardly any memory. But extensions of that browser can see the RCode page. Applies from the next start.'), flag('share_browser', L('Günlük tarayıcımda aç', 'Open in my everyday browser')))),
    ];
  }],

  about: ['help', L('Hakkında', 'About'), () => {
    const rate = h('span', '…');
    refreshRate().then(hz => (rate.textContent = `${hz} Hz`));
    return [
      h('div.about', h('img', { src: '/icon.svg', alt: '' }), h('div', h('b', 'RCode'), h('br'), h('span', L('Sürüm ', 'Version ') + S.info.version))),
      group(
        line(L('Güncellemeleri denetle', 'Check for updates'), L('Yeni sürüm var mı diye GitHub’a bakar.', 'Asks GitHub whether there is a new version.'), flag('update_check', L('Güncellemeleri denetle', 'Check for updates'))),
        line(L('Kendiliğinden kur', 'Install by itself'), L('Yeni sürümü indirip kurar; RCode’u bir sonraki açışında geçerli olur.', 'Downloads and installs new versions; they apply the next time RCode opens.'), flag('auto_update', L('Kendiliğinden kur', 'Install by itself'))),
        line(L('Sürümü şimdi denetle', 'Check now'), '', h('button.btn.small', { onclick: guard(async () => {
          const u = await drawUpdate(await api('/update', { install: false }));
          toast(u.version ? L(`Yeni sürüm var: ${u.version}. Kenar çubuğundan güncelle.`, `Version ${u.version} is there. Update from the side bar.`) : L('En son sürümdesin', 'This is the latest version'));
        }) }, L('Denetle', 'Check')))),
      group(
        line(L('Yenileme hızı', 'Refresh rate'), L('Ekranının hızına kendiliğinden uyar.', 'Follows the speed of your screen.'), rate),
        line(L('Veri klasörü', 'Data folder'), S.info.dir),
        line(L('Tarayıcı', 'Browser'), S.info.browser || L('Bulunamadı', 'Not found')),
        line(L('Komut yalıtımı', 'Command isolation'), S.info.sandbox ? L('Var', 'Available') : L('Yok', 'Not available')),
        line(L('Lisans', 'Licence'), 'MIT')),
      h('p.hint', L('RCode kullanım verisi toplamaz. İstekler seçtiğin sağlayıcıya gider; güncelleme denetimi açıksa bir de GitHub’a sorulur.', 'RCode collects no usage data. Requests go to the provider you choose and, if update checks are on, to GitHub.')),
    ];
  }],
};

/** Pictures per second this window really gets, measured over a second at most. */
const refreshRate = () => new Promise(done => {
  const at = [];
  const tick = now => {
    at.push(now);
    if (at.length < 100 && now - at[0] < 1000) return requestAnimationFrame(tick);
    const gaps = at.slice(1).map((t, i) => t - at[i]).sort((a, b) => a - b);
    // Skipped frames would lower an average, so only the shorter half counts.
    const half = gaps.slice(0, Math.ceil(gaps.length / 2));
    done(Math.round(1000 * half.length / half.reduce((a, b) => a + b, 0)));
  };
  requestAnimationFrame(tick);
});

function mcpForm(m) {
  const input = (value, attrs) => h('input.input', { value, spellcheck: 'false', ...attrs });
  const name = input(m?.name || '', { placeholder: L('dosyalar', 'files') });
  const command = input(m?.command || '', { class: 'mono', placeholder: 'npx -y @modelcontextprotocol/server-filesystem .' });
  const env = h('textarea.input.mono', { rows: 3, spellcheck: 'false', value: (m?.env || []).map(k => k + '=').join('\n'), placeholder: 'NAME=value' });
  const label = h('span', L('Ortam değişkenleri', 'Environment variables'));
  const remote = () => (label.textContent = /^https?:/.test(command.value.trim()) ? L('İstek başlıkları', 'Request headers') : L('Ortam değişkenleri', 'Environment variables'));
  command.oninput = remote;
  remote();
  const message = h('p.message', { hidden: true, role: 'status' });
  const save = guard(async e => {
    const b = e.currentTarget;
    b.disabled = true;
    message.hidden = false;
    message.className = 'message';
    message.textContent = L('Sunucu başlatılıyor. İlk seferde indirme sürebilir.', 'Starting the server. The first time it may have to be downloaded.');
    const pairs = env.value.split('\n').filter(l => l.includes('=')).map(l => [l.slice(0, l.indexOf('=')).trim(), l.slice(l.indexOf('=') + 1).trim()]);
    try {
      const r = await api('/mcp', { old: m?.name || '', name: name.value, command: command.value.trim(), env: Object.fromEntries(pairs), enabled: true });
      S.cfg = r.config;
      toast(L(`${name.value.trim()} bağlandı, ${r.tools} araç`, `${name.value.trim()} connected, ${r.tools} tools`));
      show('mcp');
    } catch (e) {
      message.className = 'message bad';
      message.textContent = e.message;
    } finally {
      b.disabled = false;
    }
  });
  const remove = guard(async () => {
    if (!(await confirm(L(`${m.name} kaldırılsın mı?`, `Remove ${m.name}?`), L('Sunucunun kaydı ve değişkenleri silinir.', 'The entry and its variables are deleted.'), L('Kaldır', 'Remove'), 'bad'))) return;
    S.cfg = await api('/mcp/remove', { name: m.name });
    show('mcp');
  });
  setTimeout(() => name.focus());
  return h('div.pform', field(L('Ad', 'Name'), name), field(L('Komut veya adres', 'Command or address'), command, L('Komut bilgisayarında senin yetkinle çalışır. Yalnızca güvendiğin sunucuları ekle.', 'The command runs on your computer with your rights. Only add servers you trust.')),
    h('label.field', label, env, h('small', m?.env.length ? L('Boş bırakılan değer kayıtlı haliyle kalır.', 'A value left empty stays as it was saved.') : L('Her satıra bir tane.', 'One per line.'))), message,
    h('div.acts', m && h('button.btn.bad.left', { onclick: remove }, L('Kaldır', 'Remove')), h('button.btn', { onclick: () => show('mcp') }, L('Vazgeç', 'Cancel')), h('button.btn.main', { onclick: save }, L('Bağlan ve kaydet', 'Connect and save'))));
}

const inFolder = () => '?ws=' + encodeURIComponent(current()?.workspace || S.folder);

/** Shows what a skill says. The user's own ones open in the form. */
const openSkill = guard(async name => {
  const s = await api(`/skills/${encodeURIComponent(name)}${inFolder()}`);
  if (s.source === 'own') return skillForm(s);
  const copy = h('button.btn', { onclick: () => skillForm({ ...s, copied: true }) }, L('Kendine göre değiştir', 'Make it your own'));
  const why = s.source === 'builtin' ? L('Metin model için yazıldı, bu yüzden İngilizce. Kendi kopyanı Türkçe yazabilirsin.', '') : '';
  body.replaceChildren(h('h2', s.name), h('p.lead', s.about), h('div.md.skill', { html: markdown(s.text) }), h('p.hint', why), h('div.acts', h('button.btn', { onclick: () => show('skills') }, L('Geri', 'Back')), copy));
  body.scrollTop = 0;
});

function skillForm(s) {
  const own = s && !s.copied, old = own ? s.name : '';
  const name = h('input.input', { value: s?.name || '', placeholder: L('surum-notu', 'release-notes'), spellcheck: 'false' });
  const when = h('textarea.input', { rows: 2, value: s?.when || '', placeholder: L('Sürüm notu yazar. Kullanıcı sürüm notu veya "neler yeni" istediğinde kullan.', 'Writes release notes. Use it when the user asks for release notes or "what is new".') });
  const what = h('textarea.input.mono', { rows: 14, value: s?.text || '', spellcheck: 'false', placeholder: L('1. Son sürümden bu yana yapılan kayıtları oku.\n2. Kullanıcının fark edeceklerini seç.\n3. CHANGELOG.md dosyasının başına yaz.', '1. Read the commits since the last release.\n2. Pick what users will notice.\n3. Write it at the top of CHANGELOG.md.') });
  let manual = !!s?.manual;
  const keep = guard(async () => {
    await api('/skills', { old, name: name.value.trim().replace(/^\//, ''), when: when.value, text: what.value, manual });
    show('skills');
  });
  const remove = guard(async () => {
    if (!(await confirm(L(`${old} silinsin mi?`, `Delete ${old}?`), L('Yazdığın talimatlar silinir.', 'The instructions you wrote are deleted.'), L('Sil', 'Delete'), 'bad'))) return;
    await api('/skills/' + encodeURIComponent(old), null, 'DELETE');
    show('skills');
  });
  body.replaceChildren(h('h2', own ? s.name : L('Yeni beceri', 'New skill')), h('div.pform',
    field(L('Ad', 'Name'), name),
    field(L('Ne yapar, ne zaman kullanılır?', 'What does it do, and when?'), when, L('Model beceriyi buna bakarak seçer.', 'The model picks the skill by this.')),
    field(L('Talimatlar', 'Instructions'), what, L('$ARGUMENTS, komuttan sonra yazılan metindir.', '$ARGUMENTS is the text after the command.')),
    h('div.field.side', h('span.grow', L('Yalnızca ben başlatayım', 'Only I may start it')), toggle(manual, v => (manual = v), L('Yalnızca ben başlatayım', 'Only I may start it'))),
    h('div.acts', own && h('button.btn.bad.left', { onclick: remove }, L('Sil', 'Delete')), h('button.btn', { onclick: () => show('skills') }, L('Vazgeç', 'Cancel')), h('button.btn.main', { onclick: keep }, L('Kaydet', 'Save')))));
  body.scrollTop = 0;
  (s ? what : name).focus({ preventScroll: true });
}

/** Asks for the price of a model the provider reports none for. */
function askPrice(id, model, done) {
  const now = price(id, model) || ['', ''];
  const input = (v, label) => h('input.input', { type: 'number', min: 0, step: 'any', value: v, 'aria-label': label });
  const a = input(now[0], L('Giriş', 'Input')), b = input(now[1], L('Çıkış', 'Output'));
  sheet({
    title: model,
    body: h('div.duo', field(L('Giriş, 1 milyon belirteç', 'Input, 1 million tokens'), a, L('dolar', 'dollars')), field(L('Çıkış, 1 milyon belirteç', 'Output, 1 million tokens'), b, L('dolar', 'dollars'))),
    actions: [cancel(), [L('Kaydet', 'Save'), 'main', async () => {
      await saveConfig({ prices: { ...S.cfg.prices, [`${id}/${model}`]: [+a.value || 0, +b.value || 0] } });
      done();
    }]],
  });
}

// ---------- window ----------

function show(name) {
  page = name;
  for (const b of nav.children) b.setAttribute('aria-current', String(b.dataset.page === name));
  const content = PAGES[name][2]();
  if (content) body.replaceChildren(h('h2', PAGES[name][1]), ...[content].flat().filter(Boolean));
  body.scrollTop = 0;
}

export function openSettings(start) {
  if ($('.settings')) return;
  nav = h('nav', Object.entries(PAGES).map(([k, [glyph, label]]) => h('button', { 'data-page': k, onclick: () => show(k) }, icon(glyph), h('span', label))));
  body = h('div.page');
  const box = h('div.sheet.settings', { role: 'dialog', 'aria-modal': 'true', 'aria-label': L('Ayarlar', 'Settings') }, nav, body);
  const close = overlay(box, () => emit('config'));
  box.append(iconButton('close', L('Kapat', 'Close'), close));
  show(PAGES[start] ? start : page || 'providers');
}

