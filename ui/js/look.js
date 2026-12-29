// The user's own style sheet and script, which the agent can write. The style applies as soon as the
// file changes. The script has all the rights of this window, so it runs only after the user has seen
// it and said yes, and only as long as it stays the same.
import { api } from './api.js';
import { cancel, guard, sheet } from './dialogs.js';
import { h } from './dom.js';
import { L } from './i18n.js';

let css = '', running = '', asked = '';
const link = h('link', { rel: 'stylesheet' });

function run(hash) {
  // A script that ran cannot be taken back without loading the window again.
  if (running) return location.reload();
  running = hash;
  document.head.append(h('script', { type: 'module', src: `/custom.js?v=${hash}` }));
}

function ask(look) {
  asked = look.hash;
  sheet({
    title: L('Bu kod çalışsın mı?', 'Run this code?'),
    body: h('div.stack',
      h('p', L('RCode’un arayüzüne yeni kod yazıldı. Çalışırsa RCode’da senin yapabildiğin her şeyi yapabilir: görev başlatmak, komut çalıştırmak, ayarları değiştirmek. Ne olduğunu bilmiyorsan izin verme.',
        'New code was written for RCode’s window. If it runs it can do everything you can do in RCode: start tasks, run commands, change settings. Do not allow it unless you know what it is.')),
      h('pre.lookcode', look.js)),
    actions: [cancel(), [L('İzin ver', 'Allow'), 'main', guard(async () => {
      await api('/look/allow', { hash: look.hash });
      run(look.hash);
    })]],
  });
}

export async function refreshLook() {
  const look = await api('/look').catch(() => null);
  if (!look) return;
  if (look.css !== css) {
    css = look.css;
    link.href = `/custom.css?v=${Date.now()}`;
    document.head.append(link);
  }
  if (look.allowed) {
    if (running !== look.hash) run(look.hash);
  } else if (running) location.reload();
  else if (look.js && asked !== look.hash) ask(look);
}

export function startLook() {
  refreshLook();
  setInterval(() => document.hidden || refreshLook(), 3000);
}
