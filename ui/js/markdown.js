// Markdown, code colouring and diffs. Input is escaped first: text from the model never becomes markup.
import { L } from './i18n.js';

const ENTITIES = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
export const escape = s => String(s).replace(/[&<>"']/g, c => ENTITIES[c]);

// ---------- code ----------

const KEYWORDS = new Set((
  'fn let mut pub use mod impl struct enum trait match async await move const var function return if else for while loop in of ' +
  'import from export default class extends new this self super def try catch except finally raise throw with as and or not is ' +
  'None True False null true false undefined type interface package func go defer static void int string bool public private ' +
  'echo cd then fi do done break continue yield lambda where del global pass elif case switch require unsafe dyn ref crate'
).split(' '));

/** Colours the words, texts, numbers and comments that most languages share. */
export function colour(source, language = '') {
  if (/^(html|xml|svg|vue)$/i.test(language)) {
    return escape(source).replace(/(&lt;\/?)([\w-]+)/g, '$1<i class="k">$2</i>').replace(/(&quot;.*?&quot;)/g, '<i class="s">$1</i>');
  }
  const hash = /^(py|python|sh|bash|zsh|toml|ya?ml|rb|ruby|dockerfile|ini|powershell|ps1|makefile)$/i.test(language);
  const comment = hash ? '#[^\\n]*' : '\\/\\/[^\\n]*|\\/\\*[\\s\\S]*?\\*\\/';
  const text = '"(?:\\\\.|[^"\\\\\\n])*"|\'(?:\\\\.|[^\'\\\\\\n])*\'|`(?:\\\\.|[^`\\\\])*`';
  const parts = new RegExp(`(${comment})|(${text})|\\b(\\d[\\w.]*)\\b|([A-Za-z_]\\w*)`, 'g');
  let out = '', last = 0;
  for (const m of source.matchAll(parts)) {
    const word = m[4], end = m.index + m[0].length;
    const kind = m[1] ? 'c' : m[2] ? 's' : m[3] ? 'n' : KEYWORDS.has(word) ? 'k' : source[end] === '(' ? 'f' : '';
    out += escape(source.slice(last, m.index));
    out += kind ? `<i class="${kind}">${escape(m[0])}</i>` : escape(m[0]);
    last = end;
  }
  return out + escape(source.slice(last));
}

/** Language of a file, judged by its name. */
export const languageOf = path => (path.match(/\.([\w-]+)$/)?.[1] || path.split('/').pop()).toLowerCase();

// ---------- text ----------

// Something like src/app.js or app.js:42 opens in the file tab when clicked; window.status does not.
const NAME = /^(?:\.\/)?[\w@.-]+(?:\/[\w@.-]+)*\.[A-Za-z]\w{0,9}(?::\d+)?$/;
const KNOWN = /\/|:\d+$|\.([cm]?[jt]sx?|s?css|less|html?|json[c5l]?|mdx?|txt|py|rs|go|java|kts?|swift|[ch](pp|xx)?|cs|rb|php|sh|ps1|bat|cmd|ya?ml|toml|lock|ini|env|cfg|conf|sql|xml|svg|png|jpe?g|gif|webp|ico|vue|svelte|astro|csv|pdf|docx|xlsx|pptx|log|gradle|dart|lua|zig|woff2?|mp[34]|webm|mov|mkv|wav|ogg|zip|exe)$/i;
const isFile = s => NAME.test(s) && KNOWN.test(s);

/** Path in a link to a file of the project; empty for addresses, places in the text, and broken ones. */
function linkedFile(target) {
  if (/^(#|\/\/|(?![a-z]:[\\/])[a-z][\w+.-]*:)/i.test(target)) return '';
  try {
    return decodeURIComponent(target.replace(/#L(\d+).*$/, ':$1').replace(/#.*$/, '')).replace(/^\.\//, '');
  } catch {
    return '';
  }
}

function inline(s) {
  // Finished pieces are kept aside so that later rules do not touch them.
  const kept = [];
  const keep = html => `\u0000${kept.push(html) - 1}\u0000`;
  const link = (url, text) => keep(`<a href="${url}" target="_blank" rel="noreferrer noopener">${text}</a>`);
  s = s.replace(/\u0000/g, '').replace(/(`+)(.+?)\1/g, (_, ticks, body) => {
    const code = escape(body.trim());
    return keep(isFile(body.trim()) ? `<button class="path" type="button" data-path="${code}">${code}</button>` : `<code>${code}</code>`);
  });
  s = s.replace(/!?\[([^\]]+)\]\((?:<([^<>\n]+)>|((?:[^()\n]|\([^()\n]*\))+?))(?:\s+"[^"]*")?\)/g, (whole, text, a, b) => {
    const path = linkedFile((a || b).trim());
    return path ? keep(`<button class="path named" type="button" data-path="${escape(path)}" title="${escape(path)}">${escape(text)}</button>`) : whole;
  });
  s = escape(s)
    .replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, (_, text, url) => link(url, text))
    .replace(/(^|[\s(])(https?:\/\/[^\s<)]+[^\s<).,;:!?])/g, (_, before, url) => before + link(url, url))
    .replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
    .replace(/(^|[^\w*])\*([^\s*][^*]*?)\*(?!\w)/g, '$1<em>$2</em>')
    .replace(/~~(.+?)~~/g, '<s>$1</s>');
  for (let i = 0; i < 3; i++) s = s.replace(/\u0000(\d+)\u0000/g, (_, n) => kept[n]);
  return s;
}

// A link to a file on a line of its own, perhaps in bold or as a point of a list.
const LINKED = /^\s*(?:[-*+]\s+)?(?:\*\*)?!?\[([^\]]+)\]\((?:<([^<>\n]+)>|((?:[^()\n]|\([^()\n]*\))+?))\)(?:\*\*)?\s*$/;
function card(line) {
  const m = line.match(LINKED), path = m && linkedFile((m[2] || m[3]).trim());
  return path && /\.\w+$/.test(path) ? `<file-card path="${escape(path)}" name="${escape(m[1])}"></file-card>` : '';
}

const RULE = /^\s*([-*_])(\s*\1){2,}\s*$/;
const ITEM = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/;
const startsBlock = l => /^\s*(```|#{1,6}\s|[-*+]\s|\d+[.)]\s|>|\|)/.test(l) || RULE.test(l);

export const codeBlock = (text, language) =>
  `<figure class="code"><figcaption><span>${escape(language || L('metin', 'text'))}</span><button type="button" data-copy>${L('Kopyala', 'Copy')}</button></figcaption><pre>${colour(text, language)}</pre></figure>`;

export function markdown(source) {
  const lines = source.replace(/\r/g, '').split('\n');
  let i = 0;

  const list = indent => {
    const ordered = /^\s*\d/.test(lines[i]);
    let out = ordered ? `<ol start="${parseInt(lines[i], 10) || 1}">` : '<ul>';
    while (i < lines.length) {
      const m = lines[i].match(ITEM);
      if (!m || m[1].length < indent) break;
      if (/\d/.test(m[2]) !== ordered && m[1].length <= indent + 1) break;
      i++;
      let text = m[3], box = '', inner = '';
      const task = text.match(/^\[([ xX])\]\s+(.*)/);
      if (task) {
        box = `<span class="box${task[1] === ' ' ? '' : ' on'}"></span>`;
        text = task[2];
      }
      while (i < lines.length) {
        const next = lines[i].match(ITEM);
        if (next && next[1].length > m[1].length + 1) inner += list(next[1].length);
        else if (next) break;
        else if (!lines[i].trim() && /^\s{2,}\S/.test(lines[i + 1] || '')) i++;
        else if (/^\s{2,}\S/.test(lines[i]) && !/^\s*```/.test(lines[i])) text += ' ' + lines[i++].trim();
        else break;
      }
      out += `<li>${box}${inline(text)}${inner}</li>`;
      if (lines[i] === '' && ITEM.test(lines[i + 1] || '')) i++;
    }
    return out + (ordered ? '</ol>' : '</ul>');
  };

  const table = () => {
    const cells = r => r.trim().replace(/^\||\|$/g, '').split('|').map(c => inline(c.trim()));
    let out = `<div class="wide"><table><thead><tr>${cells(lines[i]).map(c => `<th>${c}</th>`).join('')}</tr></thead><tbody>`;
    for (i += 2; i < lines.length && /^\s*\|/.test(lines[i]); i++) out += `<tr>${cells(lines[i]).map(c => `<td>${c}</td>`).join('')}</tr>`;
    return out + '</tbody></table></div>';
  };

  let out = '';
  while (i < lines.length) {
    const l = lines[i], fence = l.match(/^\s*(`{3,})\s*([\w+#.-]*)/), heading = l.match(/^\s*(#{1,6})\s+(.*)/);
    if (!l.trim()) i++;
    else if (card(l)) out += card(lines[i++]);
    else if (fence) {
      const body = [];
      for (i++; i < lines.length && !lines[i].trim().startsWith(fence[1]); i++) body.push(lines[i]);
      i++;
      out += codeBlock(body.join('\n'), fence[2]);
    } else if (heading) {
      const n = Math.min(heading[1].length + 1, 4);
      out += `<h${n}>${inline(heading[2])}</h${n}>`;
      i++;
    } else if (RULE.test(l)) {
      out += '<hr>';
      i++;
    } else if (ITEM.test(l)) out += list(l.match(/^\s*/)[0].length);
    else if (/^\s*>/.test(l)) {
      const body = [];
      while (/^\s*>/.test(lines[i] || '')) body.push(lines[i++].replace(/^\s*>\s?/, ''));
      out += `<blockquote>${markdown(body.join('\n'))}</blockquote>`;
    } else if (/^\s*\|/.test(l) && /^\s*\|?[\s:|-]+$/.test(lines[i + 1] || '')) out += table();
    else {
      const body = [lines[i++]];
      while (i < lines.length && lines[i].trim() && !startsBlock(lines[i]) && !card(lines[i])) body.push(lines[i++]);
      out += `<p>${body.map(inline).join('<br>')}</p>`;
    }
  }
  return out;
}

// ---------- diffs ----------

/** Rows with line numbers for a unified diff. A new file is shown plain: everything in it is new. */
export function diffRows(diff) {
  const added = /^@@ -0,0 /m.test(diff) ? '' : ' class="add"';
  let before = 0, after = 0;
  const rows = diff.split('\n').filter(l => l && !l.startsWith('\\')).map(l => {
    const hunk = l.match(/^@@ -(\d+)(?:,\d+)? \+(\d+)/);
    if (hunk) {
      const start = !before && !after && +hunk[2] <= 1;
      [before, after] = [+hunk[1], +hunk[2]];
      return start ? '' : `<div class="hunk">${L(`${after}. satır`, `Line ${after}`)}</div>`;
    }
    const text = escape(l.slice(1)) || ' ';
    if (l[0] === '+') return `<div${added}><b>${after++}</b><span>${text}</span></div>`;
    if (l[0] === '-') return `<div class="del"><b>${before++}</b><span>${text}</span></div>`;
    before++;
    return `<div><b>${after++}</b><span>${text}</span></div>`;
  });
  return rows.join('');
}
