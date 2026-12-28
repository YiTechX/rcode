// Entry point: loads the state, sets the language, then starts the interface.
import { api } from './api.js';
import { setLanguage } from './i18n.js';

try {
  const info = await api('/state');
  setLanguage(info.lang);
  // Loaded afterwards because the modules read their texts while loading.
  const { start } = await import('./shell.js');
  start(info);
} catch (e) {
  const home = document.createElement('div');
  home.className = 'home';
  const title = document.createElement('h1');
  title.textContent = 'RCode';
  const text = document.createElement('p');
  text.className = 'lead';
  text.textContent = e.message;
  home.append(title, text);
  document.getElementById('side').hidden = true;
  document.getElementById('main').replaceChildren(home);
  console.error(e);
}
