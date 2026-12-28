// The answer while it is still arriving.
//
// Providers send text in bursts. It is shown evenly and a moment later, and only the paragraph being
// written is drawn again. Drawing the whole answer for every piece would take longer the longer the
// answer gets, and at 144 Hz a frame has less than 7 ms.
import { $, h } from './dom.js';
import { codeBlock, colour, markdown } from './markdown.js';

const calm = matchMedia('(prefers-reduced-motion: reduce)');
/** How far the shown text stays behind, in milliseconds. */
const BEHIND = 110;
/** How long a new paragraph takes to become fully visible. */
const FADE = 340;
const FENCE = /^\s*(`{3,})\s*([\w+#.-]*)/;
/** Lines after an empty one that may still belong to the block before it. */
const GOES_ON = /^(\s|[-*+]\s|\d+[.)]\s|>|\|)/;

/** Hides markup that has begun but is not complete, so that no stray characters flash up. */
function tidy(text) {
  let s = text
    .replace(/(^|\n)[ \t]*(#{1,6}|[-+*]|\d+[.)]?|`{1,3})[ \t]*$/, '$1')
    // The head of a table is only recognised once the line below it is there.
    .replace(/(^|\n)[ \t]*\|[^\n]*(\n[ \t|:-]*)?$/, '$1')
    .replace(/\[([^\]\n]*)\]\([^)\n]*$/, '$1')
    .replace(/[*`~]+$/, '');
  const open = s.slice(s.lastIndexOf('\n\n') + 1);
  const odd = mark => open.split(mark).length % 2 === 0;
  if (odd('`')) s += '`';
  else if (odd('**')) s += '**';
  return s;
}

const nodes = html => {
  const t = document.createElement('template');
  t.innerHTML = html;
  return [...t.content.childNodes];
};

export class Stream {
  constructor() {
    this.node = h('div.md');
    this.text = '';
    /** Number of characters on the page; grows by fractions. */
    this.shown = 0;
    this.drawn = 0;
    /** Start of the part that is drawn again, and of the first line that was not looked at yet. */
    this.from = this.at = 0;
    this.tail = [];
    this.behind = BEHIND;
  }

  push(piece) {
    this.text += piece;
    this.frame ||= requestAnimationFrame(this.paint);
  }

  /** The complete text is known. What is still missing runs out by itself. */
  finish(text) {
    if (this.text.trim() === text.trim()) this.behind = BEHIND / 2;
    else {
      cancelAnimationFrame(this.frame);
      this.node.innerHTML = markdown(text);
    }
    return this.node;
  }

  paint = now => {
    const all = this.text.length, dt = Math.min(50, now - (this.last || now - 8));
    this.last = now;
    this.shown += (all - this.shown) * (1 - Math.exp(-dt / this.behind));
    if (calm.matches || all - this.shown < 1) this.shown = all;
    let end = Math.floor(this.shown);
    // Never half of a character that takes two places.
    if (/[\ud800-\udbff]/.test(this.text[end - 1] || '')) end--;
    if (end > this.drawn) this.draw((this.drawn = end));
    this.frame = this.shown < all ? requestAnimationFrame(this.paint) : 0;
    if (!this.frame) this.last = 0;
  };

  draw(end) {
    const { text } = this;
    for (let next; (next = text.indexOf('\n', this.at) + 1) && next <= end; this.at = next) {
      const line = text.slice(this.at, next - 1);
      if (this.code) this.codeLine(line, next);
      else {
        const fence = line.match(FENCE);
        if (fence) {
          this.settle(this.at);
          this.openCode(fence, next);
        } else if (line.trim() && this.gap && !GOES_ON.test(line)) this.settle(this.at);
        this.gap = !line.trim();
      }
    }
    const rest = text.slice(this.code ? this.at : this.from, end);
    if (this.code) this.code.line.innerHTML = /^\s*`+$/.test(rest) ? '' : colour(rest, this.code.language);
    else this.replace(markdown(tidy(rest)));
  }

  replace(html) {
    const fresh = nodes(html);
    const block = fresh.findLast(n => n.nodeType === 1), key = `${this.from} ${fresh.length}`;
    if (key !== this.block) [this.block, this.born] = [key, performance.now()];
    for (const n of this.tail) n.remove();
    this.node.append(...fresh);
    this.tail = fresh;
    // The paragraph being written is a new element every time, so its way in goes on where it was.
    const age = performance.now() - this.born;
    if (block && age < FADE && !calm.matches) block.animate([{ opacity: 0 }, { opacity: 1 }], { duration: FADE, easing: 'ease-out' }).currentTime = age;
  }

  /** Everything up to here is final. */
  settle(end) {
    this.replace(markdown(this.text.slice(this.from, end)));
    this.tail = [];
    this.from = end;
  }

  // Code grows line by line.

  openCode([, fence, language], start) {
    const [box] = nodes(codeBlock('', language)), line = h('span');
    $('pre', box).append(line);
    this.node.append(box);
    this.code = { box, line, fence, language, start };
  }

  codeLine(line, next) {
    const c = this.code;
    if (!line.trim().startsWith(c.fence)) return c.line.before(...nodes(colour(line + '\n', c.language)));
    const body = this.text.slice(c.start, Math.max(c.start, this.at - 1));
    // Comments and texts over several lines can only be coloured as a whole.
    if (/\/\*|`|"""/.test(body)) c.box.replaceWith(...nodes(codeBlock(body, c.language)));
    else c.line.remove();
    this.code = null;
    this.from = next;
    this.gap = true;
  }
}
