// Requests to the local server and the stream of events coming back.
import { L } from './i18n.js';

// The address RCode opens ends in #secret. It moves to the session storage and out of the address bar.
if (location.hash.length > 1) {
  sessionStorage.rcode = location.hash.slice(1);
  history.replaceState(null, '', '/');
}
const token = sessionStorage.rcode || '';

export async function api(path, body, method = body ? 'POST' : 'GET') {
  const headers = { authorization: 'Bearer ' + token };
  if (body) headers['content-type'] = 'application/json';
  let r;
  try {
    r = await fetch('/api' + path, { method, headers, body: body && JSON.stringify(body) });
  } catch {
    throw new Error(L('RCode yanıt vermiyor. Program kapanmış olabilir.', 'RCode does not answer. The program may have been closed.'));
  }
  const text = await r.text();
  let v;
  try {
    v = JSON.parse(text);
  } catch {
    v = { error: text };
  }
  if (!r.ok) throw Object.assign(new Error(v.error || L('İstek başarısız', 'The request failed')), { status: r.status });
  return v;
}

/** Opens a page in the user's own browser. RCode's window has a profile of its own, without their sign-ins. */
/** Opens the folder of a task or a file in it: in the file manager, or in the user's editor. */
export const outside = (id, path = '', editor = false) => api(`/sessions/${id}/show`, { path, editor });

export const openLink = url => api('/open', { url }).catch(() => window.open(url, '_blank', 'noreferrer'));

/** Address of a picture that belongs to a task. */
export const picture = (task, path) =>
  `/api/sessions/${task}/${path}${path.includes('?') ? '&' : '?'}token=${encodeURIComponent(token)}`;

/** Keeps the event stream open. `onAgain` runs after a lost connection is back. */
export function listen(onEvent, onAgain) {
  let again = false;
  const connect = () => {
    const w = new WebSocket(`ws://${location.host}/api/ws?token=${encodeURIComponent(token)}`);
    let opened = false;
    w.onopen = () => {
      opened = true;
      if (again) onAgain();
      again = true;
    };
    w.onmessage = e => onEvent(JSON.parse(e.data));
    w.onclose = () => setTimeout(connect, opened ? 800 : 3000);
  };
  connect();
}
