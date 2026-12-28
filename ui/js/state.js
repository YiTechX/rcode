// What the interface knows, and the few actions many parts of it need.
import { api } from './api.js';
import { L } from './i18n.js';
import { icon } from './dom.js';

export const S = {
  /** Settings without secrets. */
  cfg: null,
  /** Facts about this computer: os, version, browser, folders. */
  info: null,
  /** Tasks by id, without their messages. */
  tasks: new Map(),
  /** Id of the open task; null on the home screen. */
  open: null,
  /** The open task with its messages. */
  task: null,
  /** Folder chosen on the home screen, empty for a new project, and whether to work in a separate copy. */
  folder: '',
  separate: false,
  /** Text, pictures and attachments not sent yet, by task id ('' for the home screen). */
  drafts: new Map(),
  /** Message waiting for the running task to finish, by task id. */
  queue: new Map(),
  /** Tasks that ended while another one was open. */
  unseen: new Set(),
};

// ---------- events between modules ----------

const listeners = new Map();

export function on(name, f) {
  if (!listeners.has(name)) listeners.set(name, new Set());
  listeners.get(name).add(f);
  return () => listeners.get(name).delete(f);
}
export const emit = (name, v) => listeners.get(name)?.forEach(f => f(v));

// ---------- questions about the state ----------

export const provider = id => S.cfg.providers.find(p => p.id === id);
export const current = () => S.tasks.get(S.open);

/** Mode, model and folder that apply to what is on screen. */
export const setup = () =>
  current() || { mode: S.cfg.mode, provider: S.cfg.provider, model: S.cfg.model, workspace: S.folder, context: 0 };

export const project = ws => ({ notes: '', check: '', allow: [], deny: [], ...S.cfg.projects[ws] });

/** Folder whose settings apply: a separate copy uses those of the project it was made from. */
export const home = task => task.origin || task.workspace;

/** Context window of a model. */
export function contextSize(id, model) {
  const p = provider(id);
  return p?.info?.[model]?.context || p?.context || 128_000;
}

/** Dollars per million input and output tokens, or null if unknown. */
export function price(id, model) {
  const own = S.cfg.prices[`${id}/${model}`];
  if (own) return own;
  const i = provider(id)?.info?.[model];
  return i && (i.input || i.output) ? [i.input, i.output] : null;
}

export function draft(id = S.open || '') {
  if (!S.drafts.has(id)) S.drafts.set(id, { text: '', images: [], attachments: [] });
  return S.drafts.get(id);
}

export const MODES = {
  plan: [L('Plan', 'Plan'), L('Okur ve planlar, hiçbir şeyi değiştirmez', 'Reads and plans, changes nothing')],
  safe: [L('Güvenli', 'Safe'), L('Her değişiklik ve komut için sorar', 'Asks before every change and command')],
  sandbox: [L('Sandbox', 'Sandbox'), L('Klasör dışına yazamaz, komutlar internetsiz çalışır', 'Cannot write outside the folder, commands run offline')],
  turbo: [L('Turbo', 'Turbo'), L('Klasörde serbest, riskli işlerde sorar', 'Free inside the folder, asks for risky steps')],
  full: [L('Tam erişim', 'Full access'), L('Hiçbir şey sormaz', 'Never asks')],
};

export const modeIcon = m => icon(m, 'm-' + m);

// ---------- actions ----------

export async function saveConfig(patch) {
  S.cfg = await api('/config', patch);
  emit('config');
}

export async function saveProject(ws, patch) {
  S.cfg = await api('/project', { workspace: ws, ...project(ws), ...patch });
  emit('config');
}

/** Changes mode or model: of the open task, or of the next one. */
export async function change(patch) {
  if (S.open) return api(`/sessions/${S.open}`, patch, 'PATCH');
  return saveConfig(patch);
}

/** Opens a task, or the home screen with null. */
export async function openTask(id) {
  S.open = id;
  S.task = null;
  S.unseen.delete(id);
  emit('open');
  if (!id) return;
  const t = await api('/sessions/' + id);
  if (S.open !== id) return;
  S.task = t;
  S.tasks.set(id, t);
  emit('task');
}

/** Makes a task in the chosen folder. Without one it gets a new folder, named after `text`. */
export async function createTask(text) {
  const t = await api('/sessions', { workspace: S.folder, worktree: S.separate, name: text });
  S.tasks.set(t.id, t);
  S.separate = false;
  if (!S.folder) {
    S.folder = t.workspace;
    S.info.folders = [{ path: t.workspace }, ...S.info.folders];
  }
  return t;
}

/** Sends a message to a task. While it is running the message waits. */
export async function send(id, message) {
  if (S.tasks.get(id)?.running) {
    S.queue.set(id, message);
    emit('queue', id);
    return;
  }
  await api(`/sessions/${id}/send`, message);
}
