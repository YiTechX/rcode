// A conversation as one page that needs nothing else.
import { escape, markdown } from './markdown.js';

const STYLE = `:root{color-scheme:light dark}body{max-width:720px;margin:0 auto;padding:40px 20px 80px;background:light-dark(#fff,#131314);color:light-dark(#1b1b1f,#ededef);font:16px/1.6 system-ui,sans-serif;overflow-wrap:anywhere}
h2{font-size:26px;line-height:1.25}h3{margin-top:44px;font-size:14px;color:#85858d}pre{overflow:auto;padding:14px;border:1px solid #8884;border-radius:10px;font:13px/1.55 ui-monospace,Consolas,monospace}pre i{font-style:normal}
code{padding:1px 5px;border-radius:5px;background:#8883;font:.88em ui-monospace,Consolas,monospace}figure{margin:16px 0}figcaption{font-size:12px;color:#85858d}figcaption button{display:none}
ul,ol{padding-left:22px}blockquote{margin:0;padding-left:14px;border-left:2px solid #8886;color:#85858d}table{border-collapse:collapse}td,th{padding:6px 16px 6px 0;border-bottom:1px solid #8884;text-align:left}a{color:light-dark(#0b5fd8,#6ea6ff)}footer{margin-top:60px;font-size:13px;color:#85858d}`;

export function conversationPage(title, text) {
  // Files stay on this computer, so only their names remain.
  const body = markdown(text)
    .replace(/<file-card path="([^"]*)" name="([^"]*)"><\/file-card>/g, '<p><code>$1</code> $2</p>')
    .replace(/<button class="path[^>]*>(.*?)<\/button>/g, '<code>$1</code>');
  return `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'"><title>${escape(title)}</title><style>${STYLE}</style></head><body>${body}<footer>RCode</footer></body></html>`;
}
