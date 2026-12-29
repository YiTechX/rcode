// Says in the side bar when there is a new version.
import { api, openLink } from './api.js';
import { $, h, icon } from './dom.js';
import { guard, toast } from './dialogs.js';
import { L } from './i18n.js';
import { S } from './state.js';

export async function drawUpdate(u) {
  u ||= await api('/update');
  const foot = $('#side .foot');
  $('.update', foot)?.remove();
  if (!u.version) return u;
  const label = u.installed ? L(`${u.version} hazır, yeniden aç`, `${u.version} ready, reopen`)
    : u.busy ? L('İndiriliyor…', 'Downloading…') : L(`${u.version} çıktı, güncelle`, `Update to ${u.version}`);
  foot.prepend(h('button.update', {
    disabled: u.busy,
    title: u.error || label,
    onclick: guard(async () => {
      if (u.installed) return toast(label);
      drawUpdate({ ...u, busy: true });
      const r = await api('/update', { install: true });
      drawUpdate(r);
      // If it cannot replace itself the download page will do.
      if (r.error) {
        toast(r.error, true);
        openLink(r.page);
      }
    }),
  }, icon('down'), h('span.cut', label)));
  return u;
}

export function startUpdates() {
  const look = () => S.cfg.update_check && drawUpdate().catch(() => {});
  // The first look at GitHub happens a few seconds after the start.
  setTimeout(look, 15_000);
  setInterval(look, 30 * 60_000);
}
