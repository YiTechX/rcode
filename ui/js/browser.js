// Tab that shows what the agent's browser shows.
import { openLink, picture } from './api.js';
import { $, copyText, h, icon, iconButton } from './dom.js';
import { L } from './i18n.js';
import { S } from './state.js';
import { zoom } from './thread.js';

/** Address as people would write it. Files are named relative to the folder of the task. */
function readable(url) {
  if (!url.startsWith('file:')) return url.replace(/^https?:\/\//, '').replace(/\/$/, '');
  const path = decodeURI(url.slice(7)), folder = S.task.workspace.replaceAll('\\', '/').replace(/^\/?/, '/') + '/';
  return path.startsWith(folder) ? path.slice(folder.length) : path;
}

export default {
  icon: 'globe',
  label: L('Tarayıcı', 'Browser'),
  async draw(root) {
    const shot = S.task.shot;
    if (!shot) {
      root.replaceChildren(h('div.empty', icon('globe'), h('p', L('Bir sayfa açıldığında burada canlı görünür.', 'When a page is opened, you can follow it here.'))));
      return;
    }
    if (!$('.live-page', root)) root.replaceChildren(h('div.phead'), h('div.live-page', h('img', { alt: '' }), h('i.cursor', { hidden: true })), h('p.hint'));
    const src = picture(S.open, 'shot?n=' + shot.n), page = $('.live-page', root), cursor = $('.cursor', root), web = /^https?:/.test(shot.url);
    $('.phead', root).replaceChildren(
      h('div.address', icon(web ? 'globe' : 'file', 's'), h('span.cut', readable(shot.url))),
      iconButton('copy', L('Adresi kopyala', 'Copy the address'), e => copyText(shot.url, e.currentTarget)),
      ...(web ? [iconButton('link', L('Kendi tarayıcımda aç', 'Open in my browser'), () => openLink(shot.url))] : []));
    const img = $('img', page);
    page.style.aspectRatio = `${shot.w} / ${shot.h}`;
    page.onclick = () => zoom(src);
    img.src = src;
    $('.hint', root).textContent = shot.title || '';
    cursor.hidden = !shot.cursor;
    if (shot.cursor) {
      cursor.style.left = (shot.cursor.x / shot.w) * 100 + '%';
      cursor.style.top = (shot.cursor.y / shot.h) * 100 + '%';
      // Restarts the ripple.
      cursor.replaceWith(cursor.cloneNode());
    }
  },
};
