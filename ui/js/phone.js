// Settings page: following tasks from a phone.
import { api } from './api.js';
import { h } from './dom.js';
import { guard } from './dialogs.js';
import { L } from './i18n.js';

export function phonePage() {
  const root = h('div.stack');
  const draw = v => root.replaceChildren(...(v.url ? [
    h('p', L('Telefonun kamerasıyla okut. Telefon ve bilgisayar aynı Wi-Fi’da olmalı.', 'Scan it with the camera of the phone. Both have to be in the same Wi-Fi.')),
    h('img.qr', { src: v.qr, alt: 'QR', width: 220, height: 220 }),
    h('p.mono.url', v.url),
    h('button.btn', { onclick: guard(async () => draw(await api('/phone', { on: false }))) }, L('Kapat', 'Switch off')),
  ] : [
    h('button.btn.main', { onclick: guard(async () => draw(await api('/phone', { on: true }))) }, L('Telefondan takibi aç', 'Switch on')),
  ]));
  guard(async () => draw(await api('/phone')))();
  return [
    h('p.lead', L('Görevleri telefondan izle, mesaj yaz, onay ver ve durdur. Ayarlara, dosyalara ve terminale telefondan erişilemez.', 'Watch tasks, write messages, approve and stop from your phone. Settings, files and the terminal cannot be reached from it.')),
    root,
    h('p.hint', L('Bağlantı şifrelenmez ve bu koda sahip olan görev çalıştırabilir: yalnızca kendi ağında aç, ekranını paylaşırken kodu gösterme. RCode kapanınca kendiliğinden kapanır. Windows ilk seferde izin isterse “Özel ağlar”ı seç.', 'The connection is not encrypted, and whoever has this code can run tasks: use it in your own network only and do not show the code while sharing your screen. It is off again when RCode closes. If Windows asks the first time, allow private networks.')),
  ];
}
