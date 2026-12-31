// The first screen: start a task, or connect a model if there is none yet.
import { $, h, icon } from './dom.js';
import { L } from './i18n.js';
import { emit, on, S, saveConfig } from './state.js';
import { createComposer, fill, focusComposer, folderRow } from './composer.js';
import { connector } from './connect.js';

/** Commands worth knowing: icon, what to call it, the command, and what it does. */
const PLAN = ['plan', L('Plan yap', 'Make a plan'), '/plan', L('Önce okur, planı onayına sunar', 'Reads first and shows you a plan')];
const WEB = ['globe', L('Web’de iş yap', 'Use the web'), '/browser-use', L('Web sitelerinde gezip iş yapar', 'Gets things done on websites')];
const CODE = [
  PLAN,
  ['check', L('Testleri düzelt', 'Fix the tests'), L('/düzelt', '/fix'), L('Testler geçene kadar çalışır', 'Works until the tests pass')],
  ['search', L('Kodu incele', 'Review the code'), L('/incele', '/review'), L('Değişikliklerde gerçek hata arar', 'Finds real bugs in your changes')],
  ['target', L('Hedef ver', 'Set a goal'), L('/hedef', '/goal'), L('Koşul sağlanana dek durmaz', 'Works until the goal is met')],
  WEB,
];
/** For a new project, where there is no code yet. */
const NEW = [
  PLAN,
  ['brush', L('Sayfa tasarla', 'Design a page'), '/frontend-design', L('Şablon gibi durmayan sayfa tasarlar', 'Designs pages that do not look like a template')],
  ['sandbox', L('Oyun yap', 'Make a game'), '/game', L('Oynanır bir sürümle başlar, üstüne ekler', 'Starts with something playable and builds on it')],
  WEB,
];

const ideas = () => (S.folder ? CODE : NEW).map(([sign, name, command, about]) =>
  h('button', { onclick: () => fill(command + ' '), title: `${about} (${command})` }, icon(sign), name));

function greeting() {
  const hour = new Date().getHours();
  const hello = hour >= 5 && hour < 11 ? L('Günaydın!', 'Good morning!') : hour >= 11 && hour < 18 ? L('İyi günler!', 'Good afternoon!') : L('İyi akşamlar!', 'Good evening!');
  return `${hello} ${L('Ne yapalım?', 'What’s next?')}`;
}

export function drawHome(root) {
  if (!S.cfg.providers.length) return drawFirst(root);
  root.replaceChildren(h('div.home',
    h('h1', greeting()),
    h('div.ledge', folderRow(), createComposer()),
    h('div.ideas', ideas())));
  focusComposer();
}

/** Without a model there is nothing else to do yet, so nothing else is shown. */
function drawFirst(root) {
  document.body.classList.add('fresh');
  const done = () => {
    document.body.classList.remove('fresh');
    emit('open');
  };
  const language = (code, name) => h('button', { 'aria-pressed': String(document.documentElement.lang === code), onclick: async () => {
    await saveConfig({ lang: code });
    // Every module read its texts while loading.
    location.reload();
  } }, name);
  root.replaceChildren(connector({ first: true, done }), h('div.languages', language('tr', 'Türkçe'), language('en', 'English')));
}

on('folder', () => {
  $('.ideas')?.replaceChildren(...ideas());
  if ($('.home')) focusComposer();
});
