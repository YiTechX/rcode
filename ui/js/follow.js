// Keeps the end of a conversation in view while it grows, by gliding there instead of jumping.
const calm = matchMedia('(prefers-reduced-motion: reduce)');
/** Time in which the distance shrinks to a third, in milliseconds. */
const PACE = 75;

export class Follow {
  /** `box` scrolls, `content` is what grows inside it. `onchange` is told about every movement. */
  constructor(box, content, onchange) {
    Object.assign(this, { box, onchange, on: true, seen: 0 });
    const size = new ResizeObserver(() => this.start());
    size.observe(content);
    // The composer below takes some of its height when it grows.
    size.observe(box);
    // Whoever scrolls up wants to read.
    box.addEventListener('wheel', e => e.deltaY < 0 && this.pause(), { passive: true });
    box.addEventListener('touchmove', () => this.pause(), { passive: true });
    box.addEventListener('scroll', () => this.scrolled(), { passive: true });
  }

  get left() {
    return this.box.scrollHeight - this.box.clientHeight - this.box.scrollTop;
  }

  scrolled() {
    const top = this.box.scrollTop, left = this.left;
    if (left <= 2) this.on = true;
    else if (top < this.seen - 0.5) this.pause();
    this.seen = top;
    this.onchange();
  }

  pause() {
    this.on = false;
    this.box.style.overflowAnchor = '';
  }

  /** Goes to the end and stays there. */
  end(at_once) {
    this.on = true;
    if (at_once) this.box.scrollTop = this.box.scrollHeight;
    this.seen = this.box.scrollTop;
    this.start();
  }

  /**
   * To be called after the box has got more or less room. With more room the browser moves the page
   * down, which must not count as scrolling up.
   */
  settle() {
    if (this.on) this.end();
  }

  start() {
    if (!this.on) return this.onchange();
    // The browser would move the page as well when something above changes its size.
    this.box.style.overflowAnchor = 'none';
    this.frame ||= requestAnimationFrame(this.step);
  }

  step = now => {
    this.frame = 0;
    const left = this.left;
    if (!this.on || left < 0.5) {
      this.last = 0;
      return;
    }
    const dt = Math.min(50, now - (this.last || now - 8));
    this.last = now;
    this.box.scrollTop += calm.matches ? left : Math.max(1 / devicePixelRatio, left * (1 - Math.exp(-dt / PACE)));
    this.frame = requestAnimationFrame(this.step);
  };
}
