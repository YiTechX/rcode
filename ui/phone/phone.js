// The page for a phone: tasks, one conversation, and what waits for an answer.
const token = location.hash.slice(1) || sessionStorage.token || '';
sessionStorage.token = token;
history.replaceState(null, '', '/');

const tr = navigator.language.startsWith('tr');
const L = (a, b) => (tr ? a : b);
const $ = id => document.getElementById(id);
const el = (tag, cls, ...children) => {
  const e = document.createElement(tag);
  e.className = cls;
  e.append(...children);
  return e;
};
let open = null, last = '';

async function api(path, body) {
  const r = await fetch('/api' + path, {
    method: body ? 'POST' : 'GET',
    headers: { authorization: 'Bearer ' + token, ...(body && { 'content-type': 'application/json' }) },
    body: body && JSON.stringify(body),
  });
  if (r.status === 401) throw new Error(L('Bağlantı kapandı. Bilgisayardaki yeni kodu okut.', 'The connection was closed. Scan the new code on the computer.'));
  const v = await r.json();
  if (!r.ok) throw new Error(v.error);
  return v;
}

const act = (path, body) => api(path, body).then(draw, e => alert(e.message));

function card(c) {
  const answer = (allow, text = '') => act(`/tasks/${open}/answer`, { id: c.id, allow, text });
  const button = (label, run) => {
    const b = el('button', '', label);
    b.onclick = run;
    return b;
  };
  const ask = c.tool === 'ask_user';
  const choices = ask
    ? [...(c.options || []).map(o => button(o, () => answer(true, o))), button(L('Yaz', 'Type'), () => { const t = prompt(c.title); if (t) answer(true, t); })]
    : [button(L('İzin ver', 'Allow'), () => answer(true)), button(L('Reddet', 'Deny'), () => answer(false))];
  return el('div', 'card', el('b', '', c.title), ...(c.detail ? [el('pre', '', c.detail)] : []), ...(c.why ? [el('span', 'hint', c.why)] : []), el('div', '', ...choices));
}

async function draw() {
  const main = $('main'), id = open;
  let v;
  try {
    v = await api(id ? '/tasks/' + id : '/tasks');
  } catch (e) {
    main.replaceChildren(el('p', 'hint', e.message));
    last = '';
    return;
  }
  const now = JSON.stringify([id, v]);
  if (id !== open || now === last) return;
  last = now;
  $('back').hidden = $('foot').hidden = !id;
  $('stop').hidden = !(id && v.running);
  $('title').textContent = id ? v.title : 'RCode';
  if (!id) {
    main.replaceChildren(...v.map(t => {
      const b = el('button', 'task', t.title || L('Yeni görev', 'New task'), el('small', '', t.waiting ? L('Onay bekliyor', 'Waiting for you') : t.running ? L('Çalışıyor', 'Running') : ''));
      b.onclick = () => { open = t.id; draw(); };
      return b;
    }));
    return;
  }
  const end = main.scrollHeight - main.scrollTop - main.clientHeight < 80;
  main.replaceChildren(...v.messages.map(m => el('div', m.who === 'step' ? 'step' : 'msg ' + m.who, m.text)), ...v.waiting.map(card));
  if (end) main.scrollTop = main.scrollHeight;
}

$('stop').textContent = L('Durdur', 'Stop');
$('text').placeholder = L('Mesaj yaz', 'Write a message');
$('back').onclick = () => { open = null; draw(); };
$('stop').onclick = () => act(`/tasks/${open}/stop`, {});
$('send').onclick = async () => {
  const text = $('text').value.trim();
  if (!text) return;
  try {
    await api(`/tasks/${open}/send`, { text });
    $('text').value = '';
    draw();
  } catch (e) {
    alert(e.message);
  }
};
draw();
setInterval(() => document.hidden || draw(), 2000);
