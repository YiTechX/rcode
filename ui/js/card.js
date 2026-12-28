// A file the agent hands over, inside its answer: pictures, sound and video play there.
import { api, outside, picture } from './api.js';
import { baseName, h, icon, iconButton, rise } from './dom.js';
import { guard } from './dialogs.js';
import { L } from './i18n.js';
import { S } from './state.js';

export const size = n => (n < 1024 ? `${n} B` : n < 1024 ** 2 ? `${Math.round(n / 1024)} KB` : `${(n / 1024 ** 2).toFixed(1)} MB`);

/** The last paragraph is drawn again while it arrives, so answers are kept for a moment. */
const known = new Map();
function about(task, path) {
  const key = task + path;
  if (!known.has(key)) {
    known.set(key, api(`/sessions/${task}/about?path=${encodeURIComponent(path)}`));
    setTimeout(() => known.delete(key), 3000);
  }
  return known.get(key);
}

customElements.define('file-card', class extends HTMLElement {
  async connectedCallback() {
    if (this.task) return;
    const path = this.getAttribute('path'), name = this.getAttribute('name') || baseName(path), task = (this.task = S.open);
    const line = extra => h('div.handed', h('button.grow', { type: 'button', 'data-path': path, title: path }, icon('file'), h('span.cut', name), h('span.faint', extra)),
      extra && iconButton('folder', L('Klasörde göster', 'Show in the folder'), guard(() => outside(task, path))));
    this.replaceChildren(line(''));
    // Not again while the paragraph around it is still being written.
    if (!known.has(task + path)) rise(this);
    let f;
    try {
      f = await about(task, path);
    } catch {
      return this.replaceChildren(h('div.handed', h('span.gone', icon('file'), h('span.cut', name), h('span.faint', L('bulunamadı', 'not found')))));
    }
    const src = f.media && f.media !== 'pdf' && picture(task, 'raw?path=' + encodeURIComponent(path));
    this.replaceChildren(...[
      src && (f.media === 'image' ? h('button.shown', { type: 'button', 'data-path': path, 'aria-label': name }, h('img', { src, alt: name })) : h(f.media, { src, controls: true, preload: 'metadata' })),
      line(size(f.size)),
    ].filter(Boolean));
  }
});
