// Slash commands. Those that start work are defined on the server (src/commands.rs) and fetched
// here for the list; the ones below only concern the interface, Git and the conversation.
import { api, openLink } from './api.js';
import { h } from './dom.js';
import { cancel, menu, sheet, toast } from './dialogs.js';
import { L, money, percent, short } from './i18n.js';
import { change, emit, MODES, modeIcon, price, S, setup } from './state.js';

/** Lower case without Turkish letters, so that /duzelt finds /düzelt. */
export const fold = s => s.replace(/[ıİI]/g, 'i').toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '');

const needTask = () => {
  if (!S.open) throw new Error(L('Önce bir görev aç', 'Open a task first'));
  return S.open;
};

const local = (id, tr, args, about, run) => ({ id, name: L(tr, id), alias: L(id, tr), args, about, run });

const LOCAL = [
  local('commit', 'kaydet', L('[mesaj]', '[message]'), L('Değişiklikleri Git’e kaydeder; mesaj yazmazsan o yazar', 'Commits the changes; writes the message if you do not'), async text => {
    const id = needTask(), s = await api(`/sessions/${id}/git`);
    if (!s.repo) throw new Error(L('Bu klasör bir Git deposu değil', 'This folder is not a Git repository'));
    if (!s.files.length) throw new Error(L('Kaydedilecek değişiklik yok', 'There is nothing to commit'));
    const files = s.files.flatMap(f => [f.path, f.old]).filter(Boolean);
    if (text) {
      await api(`/sessions/${id}/git`, { do: 'commit', text, files });
      toast(L(`${s.files.length} dosya kaydedildi`, `Committed ${s.files.length} files`));
      emit('git');
      return;
    }
    // Without a message the Git tab opens with a suggestion, so that nothing is committed unseen.
    emit('panel', { tab: 'git', write: true });
  }),
  local('pr', 'pr', '', L('Dal için istek metni yazar, sayfasını hazır açar', 'Writes the pull request and opens it filled in'), () => pullRequest(needTask())),
  local('undo', 'geri', '', L('Önceki bir mesaja döner, istersen dosyaları da geri alır', 'Goes back to an earlier message, and the files too if you want'), () => (needTask(), emit('rewind'))),
  local('compact', 'özet', L('[önemli konu]', '[what matters]'), L('Konuşmayı özetleyip bağlamı boşaltır', 'Summarises the conversation to free up context'), async text => {
    await api(`/sessions/${needTask()}/compact`, { text });
  }),
  local('context', 'bağlam', '', L('Bağlamı neyin doldurduğunu ve maliyeti gösterir', 'Shows what fills the context, and the cost'), () => showContext(needTask())),
  local('remember', 'hatırla', L('<not>', '<note>'), L('Bu projede hep geçerli olacak bir not ekler', 'Adds a note that applies to this project from now on'), async text => {
    await api(`/sessions/${needTask()}/remember`, { text });
    toast(L('Not eklendi. Ayarlar > Proje bölümünden düzenleyebilirsin.', 'Note added. You can edit it in Settings > Project.'));
  }),
  local('model', 'model', L('[ad]', '[name]'), L('Modeli değiştirir', 'Changes the model'), async text => {
    if (!text) return emit('pick-model');
    const all = S.cfg.providers.flatMap(p => p.models.map(m => [p.id, m]));
    const hit = all.find(([, m]) => fold(m) === fold(text)) || all.find(([, m]) => fold(m).includes(fold(text)));
    if (!hit) throw new Error(L(`"${text}" adında model yok`, `There is no model called "${text}"`));
    await change({ provider: hit[0], model: hit[1] });
    toast(hit[1]);
  }),
  local('help', 'yardım', '', L('Komutları ve kısayolları gösterir', 'Shows commands and shortcuts'), () => help()),
];

// ---------- finding and running ----------

let fromServer = [], loadedFor = null;

/** Fetches the commands that start work; a folder may bring its own. */
export async function loadCommands(force) {
  const ws = setup().workspace;
  if (!force && loadedFor === ws) return;
  loadedFor = ws;
  fromServer = await api('/commands?ws=' + encodeURIComponent(ws)).catch(() => []);
}

export const allCommands = () => [...fromServer, ...LOCAL];

/** Commands matching what was typed after the slash, best first. */
export function matching(query) {
  const q = fold(query);
  const rank = c => {
    const names = [c.name, c.alias, c.id].map(fold);
    if (names.some(n => n.startsWith(q))) return 0;
    if (names.some(n => n.includes(q))) return 1;
    return q.length > 2 && fold(c.about).includes(q) ? 2 : 3;
  };
  return allCommands().map(c => [rank(c), c]).filter(([r]) => r < 3).sort((a, b) => a[0] - b[0]).map(([, c]) => c);
}

/** Runs a command that belongs to the interface. Returns false if the text is something for the server. */
export function runLocal(text) {
  const m = text.match(/^\/(\S+)\s*([\s\S]*)$/);
  if (!m) return false;
  const c = LOCAL.find(c => [c.name, c.alias, c.id].some(n => fold(n) === fold(m[1])));
  if (!c) return false;
  if (c.args.startsWith('<') && !m[2].trim()) throw new Error(`/${c.name} ${c.args}`);
  return c.run(m[2].trim()) ?? true;
}

// ---------- longer ones ----------

/** Brings the work of a separate copy into the main folder. */
export async function mergeCopy(id) {
  const { branch } = await api(`/sessions/${id}/merge`, {});
  toast(L(`${branch} birleştirildi, kopya kaldırıldı`, `Merged ${branch} and removed the copy`));
}

export async function pullRequest(id) {
  const box = h('div.body-wait', h('i.spin'), L('Kayıtlar okunuyor, metin yazılıyor', 'Reading the commits and writing the text'));
  const title = h('input.input'), text = h('textarea.input', { rows: 12 });
  const close = sheet({ title: L('Birleştirme isteği', 'Pull request'), body: box, width: 640 });
  let r;
  try {
    r = await api(`/sessions/${id}/git/pr`, {});
  } catch (e) {
    close();
    throw e;
  }
  close();
  title.value = r.title;
  text.value = r.body;
  const open = async () => {
    await api(`/sessions/${id}/git`, { do: 'push' });
    const u = new URL(r.url), github = u.searchParams.has('title');
    const body = github ? 'body' : 'merge_request[description]';
    u.searchParams.set(github ? 'title' : 'merge_request[title]', title.value);
    u.searchParams.set(body, text.value);
    // Windows opens addresses of up to 2,083 letters, so a long text goes by the clipboard instead.
    if (u.href.length > 2000) {
      u.searchParams.delete(body);
      await navigator.clipboard.writeText(text.value);
      toast(L('Metin adrese sığmadı, panoya kopyalandı. Sayfada yapıştır.', 'The text does not fit into the address, so it was copied. Paste it on the page.'));
    }
    await openLink(u.href);
    emit('git');
  };
  sheet({
    title: L('Birleştirme isteği', 'Pull request'),
    width: 640,
    body: h('div.stack', title, text),
    actions: [
      cancel(),
      [L('Metni kopyala', 'Copy the text'), '', () => navigator.clipboard.writeText(`${title.value}\n\n${text.value}`)],
      r.url && [L('Dalı gönder ve sayfayı aç', 'Push the branch and open the page'), 'main', open],
    ].filter(Boolean),
  });
}

async function showContext(id) {
  const c = await api(`/sessions/${id}/context`), t = S.tasks.get(id);
  const names = {
    system: L('Temel talimatlar', 'Basic instructions'), tools: L('Araç tanımları', 'Tool definitions'), mcp: L('MCP araçları', 'MCP tools'),
    notes: L('Proje talimatları ve ekler', 'Project instructions and attachments'), talk: L('Konuşma', 'Conversation'),
    calls: L('Araç çağrıları', 'Tool calls'), results: L('Araç sonuçları', 'Tool results'), images: L('Görüntüler', 'Images'),
  };
  const parts = c.parts.filter(p => p[1] > 0), used = c.last || parts.reduce((n, p) => n + p[1], 0), most = Math.max(...parts.map(p => p[1]));
  const p = price(t.provider, t.model), cost = p && (t.tokens[0] * p[0] + t.tokens[1] * p[1]) / 1e6;
  sheet({
    title: L('Bağlam', 'Context'),
    width: 520,
    body: [
      h('p.figure', h('b', short(used)), ` / ${short(c.limit)}`, h('span', percent(used / c.limit))),
      h('ul.bars', parts.map(([k, n]) => h('li', h('span', names[k]), h('i', { style: `--n:${n / most}` }), h('b.num', short(n))))),
      h('p.faint', L(`Bu görevde toplam ${short(t.tokens[0])} giriş, ${short(t.tokens[1])} çıkış belirteci`, `${short(t.tokens[0])} input and ${short(t.tokens[1])} output tokens in this task`), cost ? ` · ${money(cost)}` : ''),
    ],
    actions: [[L('Özetle', 'Summarise'), '', () => api(`/sessions/${id}/compact`, { text: '' })], [L('Kapat', 'Close'), 'main']],
  });
}

const MOD = navigator.platform.startsWith('Mac') ? '⌘' : 'Ctrl';
export function help() {
  const keys = [
    [`${MOD} K`, L('Ara: görevler, dosyalar, komutlar', 'Search tasks, files and commands')],
    [`${MOD} N`, L('Yeni görev', 'New task')],
    [`${MOD} B`, L('Kenar çubuğu', 'Side bar')],
    [`${MOD} J`, L('Yan panel', 'Side panel')],
    ['Shift Tab', L('İzin modunu değiştir', 'Change the permission mode')],
    [`${MOD} Enter`, L('İzin ver', 'Allow')],
    ['Esc', L('Çalışan görevi durdur', 'Stop the running task')],
    ['@', L('Dosya ekle', 'Mention a file')],
    ['!', L('Komutu kendin çalıştır, çıktısını mesaja ekle', 'Run a command yourself and add its output')],
  ];
  sheet({
    title: L('Komutlar ve kısayollar', 'Commands and shortcuts'),
    width: 720,
    body: h('div.help',
      h('dl', allCommands().map(c => [h('dt', `/${c.name} `, h('span', c.args)), h('dd', c.about)])),
      h('dl.keys', keys.map(([k, v]) => [h('dt', k), h('dd', v)]))),
    actions: [[L('Kapat', 'Close'), 'main']],
  });
}

export function modeMenu(anchor) {
  menu(anchor, Object.entries(MODES).map(([k, [label, about]]) => ({ icon: modeIcon(k), label, about, on: setup().mode === k, run: () => change({ mode: k }) })), { width: 330 });
}
