// Light physics for the portrait illustrations beside each section.
//
// Each one hangs on a spring around its place in the layout. It bobs a
// little while idle, trails behind when the page scrolls, and can be
// grabbed and pulled: the pull stiffens the further it goes, and on
// release the spring brings it home with one soft overshoot. It only
// ever moves, never rotates, as the brandbook asks of the mascot.
//
// One animation frame loop serves every illustration and runs only while
// one of them is on screen or still settling.

const STIFFNESS = 120;
const DAMPING = 11;
const PULL_LIMIT = 140; // px the rubber band can stretch toward
const SCROLL_LAG = 0.1; // share of each scroll step the art trails by
const LAG_LIMIT = 36;
const REST = 0.05;

function rubber(distance) {
  const sign = Math.sign(distance);
  const reach = Math.abs(distance);
  return sign * PULL_LIMIT * (1 - 1 / (reach / PULL_LIMIT + 1));
}

class Body {
  constructor(el, index) {
    this.el = el;
    this.phase = index * 1.7;
    this.x = 0;
    this.y = 0;
    this.vx = 0;
    this.vy = 0;
    this.visible = false;
    this.grab = null;
  }
}

export class Drift {
  constructor(selector) {
    this.reduced = matchMedia('(prefers-reduced-motion: reduce)');
    this.bodies = [...document.querySelectorAll(selector)].map((el, i) => new Body(el, i));
    if (!this.bodies.length) return;

    this.running = false;
    this.last = 0;
    this.scrollY = scrollY;
    this.frame = this.frame.bind(this);

    const byElement = new Map(this.bodies.map((body) => [body.el, body]));
    const seen = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) byElement.get(entry.target).visible = entry.isIntersecting;
        this.wake();
      },
      { rootMargin: '80px 0px' },
    );

    for (const body of this.bodies) {
      body.el.classList.add('drift');
      body.el.draggable = false;
      seen.observe(body.el);
      this.bindPointer(body);
    }

    addEventListener('scroll', () => this.onScroll(), { passive: true });
    document.addEventListener('visibilitychange', () => this.wake());
  }

  bindPointer(body) {
    const el = body.el;
    el.addEventListener('pointerdown', (event) => {
      if (event.button !== 0) return;
      el.setPointerCapture(event.pointerId);
      body.grab = {
        id: event.pointerId,
        startX: event.clientX - this.unrubber(body.x),
        startY: event.clientY - this.unrubber(body.y),
        lastX: event.clientX,
        lastY: event.clientY,
        lastT: performance.now(),
        vx: 0,
        vy: 0,
      };
      el.classList.add('is-held');
      this.wake();
    });
    el.addEventListener('pointermove', (event) => {
      const grab = body.grab;
      if (!grab || grab.id !== event.pointerId) return;
      const now = performance.now();
      const dt = Math.max(now - grab.lastT, 1) / 1000;
      // A short running average keeps one jittery event from flinging it.
      grab.vx = grab.vx * 0.6 + ((event.clientX - grab.lastX) / dt) * 0.4;
      grab.vy = grab.vy * 0.6 + ((event.clientY - grab.lastY) / dt) * 0.4;
      grab.lastX = event.clientX;
      grab.lastY = event.clientY;
      grab.lastT = now;
      body.x = rubber(event.clientX - grab.startX);
      body.y = rubber(event.clientY - grab.startY);
    });
    const release = (event) => {
      const grab = body.grab;
      if (!grab || grab.id !== event.pointerId) return;
      // The throw carries through the rubber band, so it is damped to match.
      const give = (offset) => 1 - Math.min(Math.abs(offset) / PULL_LIMIT, 0.9);
      body.vx = grab.vx * give(body.x) * 0.5;
      body.vy = grab.vy * give(body.y) * 0.5;
      body.grab = null;
      el.classList.remove('is-held');
      this.wake();
    };
    el.addEventListener('pointerup', release);
    el.addEventListener('pointercancel', release);
    el.addEventListener('lostpointercapture', release);
  }

  // The pointer distance that the rubber band turns into this offset.
  unrubber(offset) {
    const reach = Math.min(Math.abs(offset), PULL_LIMIT * 0.99);
    return Math.sign(offset) * PULL_LIMIT * (1 / (1 - reach / PULL_LIMIT) - 1);
  }

  onScroll() {
    const step = scrollY - this.scrollY;
    this.scrollY = scrollY;
    if (this.reduced.matches) return;
    for (const body of this.bodies) {
      if (!body.visible || body.grab) continue;
      body.y = Math.max(-LAG_LIMIT, Math.min(LAG_LIMIT, body.y + step * SCROLL_LAG));
    }
    this.wake();
  }

  wake() {
    if (this.running || document.hidden) return;
    this.running = true;
    this.last = performance.now();
    requestAnimationFrame(this.frame);
  }

  frame(now) {
    const dt = Math.min((now - this.last) / 1000, 1 / 30);
    this.last = now;
    const still = this.reduced.matches;
    // Under reduced motion the spring is critically damped: home, no bounce.
    const damping = still ? 2 * Math.sqrt(STIFFNESS) : DAMPING;
    const t = now / 1000;
    let busy = false;

    for (const body of this.bodies) {
      // Off screen, or with nothing to show under reduced motion, the bob stops.
      const bobs = body.visible && !still;
      if (!body.grab && !bobs && this.atRest(body)) continue;
      if (!body.grab) {
        const homeX = bobs ? Math.sin(t * 0.55 + body.phase) * 2 : 0;
        const homeY = bobs ? Math.sin(t * 0.9 + body.phase) * 6 : 0;
        // Two half steps keep a stiff spring steady at a low frame rate.
        for (let i = 0; i < 2; i++) {
          const h = dt / 2;
          body.vx += (-STIFFNESS * (body.x - homeX) - damping * body.vx) * h;
          body.vy += (-STIFFNESS * (body.y - homeY) - damping * body.vy) * h;
          body.x += body.vx * h;
          body.y += body.vy * h;
        }
      }
      body.el.style.translate = `${body.x.toFixed(2)}px ${body.y.toFixed(2)}px`;
      if (body.grab || bobs || !this.atRest(body)) busy = true;
    }

    if (busy && !document.hidden) requestAnimationFrame(this.frame);
    else this.running = false;
  }

  atRest(body) {
    return (
      Math.abs(body.x) < REST &&
      Math.abs(body.y) < REST &&
      Math.abs(body.vx) < REST &&
      Math.abs(body.vy) < REST
    );
  }
}
