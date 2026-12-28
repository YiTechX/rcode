// What a task has to show besides its conversation, on one line above the composer: how far the plan
// is, commands that keep running, and changed files.
import { api } from './api.js';
import { $, h, icon } from './dom.js';
import { closePop, guard, popover } from './dialogs.js';
import { L } from './i18n.js';
import { current, emit, S } from './state.js';
import { known, worth } from './preview.js';
import { visible } from './panel.js';

let shape, plan;

const MARKS = { done: () => icon('check', 's'), active: t => (t.running ? h('i.spin') : icon('circle', 's')), pending: () => icon('circle', 's') };

const steps = t => t.plan.map(p => h('li', { class: p.state }, (MARKS[p.state] || MARKS.pending)(t), h('span', p.text)));

function openPlan(e) {
  plan = h('ul.steps', steps(current()));
  popover(e.currentTarget, plan, { width: 380 });
}

/** The commands that keep running, with what they print. */
function openProcesses(e) {
  const t = current();
  const rows = t.bg.map(b => {
    const out = h('pre.screen'), box = h('div.out', out);
    const look = async () => {
      const p = await api(`/sessions/${t.id}/process/${b.pid}`), end = box.scrollHeight - box.scrollTop - box.clientHeight < 30;
      out.textContent = p.out.trimEnd() || L('Henüz bir şey yazmadı', 'Nothing printed yet');
      if (end) box.scrollTop = box.scrollHeight;
      if (p.ended) stop.remove();
      return p.ended;
    };
    const stop = h('button.btn.small', { onclick: guard(() => api(`/sessions/${t.id}/kill`, { pid: b.pid })) }, L('Durdur', 'Stop'));
    const show = b.url && h('button.btn.small', { onclick: () => (closePop(), emit('panel', { tab: 'preview', what: b.url })) }, L('Önizle', 'Preview'));
    return { look, row: h('div.proc', h('header', icon('terminal', 's'), h('span.cut.mono.grow', { title: b.cmd }, b.cmd), show, stop), box) };
  });
  const pop = popover(e.currentTarget, rows.map(r => r.row), { width: 560 });
  if (!pop) return;
  // Asked for while it is open; nobody needs to know otherwise.
  const watch = guard(async ({ look }) => {
    while (pop.isConnected && !(await look())) await new Promise(done => setTimeout(done, 700));
  });
  rows.forEach(watch);
}

/** Added and removed lines of all edits so far. */
function lines() {
  const sum = [0, 0];
  for (const m of S.task?.messages || []) {
    if (m.role !== 'tool' || !m.ok || m.meta?.add == null) continue;
    sum[0] += m.meta.add;
    sum[1] += m.meta.del || 0;
  }
  return sum;
}

function planPill(t) {
  const done = t.plan.filter(p => p.state === 'done').length, all = done === t.plan.length;
  const now = t.plan.find(p => p.state === 'active') || t.plan.find(p => p.state !== 'done');
  return h('button.pill', { onclick: openPlan }, icon(all ? 'check' : 'list'), h('span.cut', all ? L('Plan tamamlandı', 'Plan completed') : now.text), h('span.num', `${done}/${t.plan.length}`));
}

export function drawPills(root) {
  const t = current(), [add, del] = lines();
  if (plan?.isConnected) plan.replaceChildren(...steps(t));
  const what = !visible('preview') && known();
  const next = JSON.stringify([t.id, t.running, t.plan, t.bg, t.changes, add, del, what]);
  if (next === shape && $('.pills', root)) return;
  shape = next;
  const pills = [
    t.plan.length > 0 && planPill(t),
    // A page that only works with the project running leads to the ways to start it.
    what && h('button.pill', { onclick: guard(async () => emit('panel', { tab: 'preview', what: await worth() })) }, icon('eye'), L('Önizle', 'Preview')),
    t.bg.length > 0 && h('button.pill', { onclick: openProcesses }, icon('terminal'), L(`${t.bg.length} işlem açık`, `${t.bg.length} running`)),
    t.changes > 0 && h('button.pill', { onclick: () => emit('panel', { tab: 'changes' }) }, icon('diff'), L(`${t.changes} dosya değişti`, `${t.changes} ${t.changes === 1 ? 'file' : 'files'} changed`), h('span.num', h('span.plus', '+' + add), del > 0 && h('span.minus', ' −' + del))),
  ].filter(Boolean);
  $('.pills', root)?.remove();
  if (pills.length) root.prepend(h('div.pills', pills));
}
