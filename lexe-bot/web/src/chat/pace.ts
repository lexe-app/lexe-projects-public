/**
 * A reply costly to draw would hold the page while it streams, so its
 * redraws are paced by what they cost. A draw that cost `t`, of `FLOOR` or
 * more, holds the next until `HOLD * t` after it ended. The draw that ends
 * the stream comes at once, and a held draw draws the latest text.
 */

/**
 * A draw that costs less than this, in ms, fits in one frame at 60 Hz, so it
 * holds nothing.
 */
export const FLOOR = 16;

/** How long a draw holds the next, in multiples of what it cost. */
export const HOLD = 4;

/** Time, as a pacer reads it. */
export interface Clock {
  /** Now, in ms. */
  now(): number;
  /** Runs `run` in `ms`; returns what cancels it. */
  later(run: () => void, ms: number): () => void;
  /**
   * Runs `run` once the frame that shows what was just drawn has ended,
   * with how long that frame's rendering took, in ms.
   */
  afterFrame(run: (rendering: number) => void): void;
}

/**
 * The browser's clock. A frame's rendering is timed from its animation frame
 * callbacks to the first task after them, which runs once style, layout and
 * paint are done, so the idle wait for the frame isn't counted.
 */
export const browserClock: Clock = {
  now: () => performance.now(),
  later(run, ms) {
    const timer = setTimeout(run, ms);
    return () => clearTimeout(timer);
  },
  afterFrame(run) {
    requestAnimationFrame(() => {
      const start = performance.now();
      setTimeout(() => run(performance.now() - start));
    });
  },
};

/**
 * Draws the values it is given, paced as the module says. A draw's cost is
 * its script time and the rendering of the frame that shows it.
 */
export class Pacer<T> {
  /** The latest value, until drawn. */
  #pending: { value: T } | null = null;
  /**
   * No streaming draw before this time. It is infinite while a draw whose
   * script alone reached `FLOOR` waits for its frame.
   */
  #until = -Infinity;
  /** The latest draw's script time, in ms. */
  #script = 0;
  #measuring = false;
  #cancel: (() => void) | null = null;

  constructor(
    private readonly draw: (value: T) => void,
    private readonly clock: Clock = browserClock,
  ) {}

  /** Draws `value` now, or once the last draw's hold has passed. */
  update(value: T, streaming: boolean): void {
    this.#pending = { value };
    if (!streaming || this.clock.now() >= this.#until) this.#flush();
    else this.#wait();
  }

  /** Drops what is held, for a reply no longer shown. */
  stop(): void {
    this.#cancel?.();
    this.#cancel = null;
    this.#pending = null;
  }

  /** Draws what is held when the hold has passed, if its end is known. */
  #wait(): void {
    if (this.#cancel || this.#until === Infinity) return;
    this.#cancel = this.clock.later(
      () => this.#flush(),
      this.#until - this.clock.now(),
    );
  }

  #flush(): void {
    this.#cancel?.();
    this.#cancel = null;
    const pending = this.#pending;
    if (!pending) return;
    this.#pending = null;

    const start = this.clock.now();
    this.draw(pending.value);
    this.#script = this.clock.now() - start;
    if (this.#script >= FLOOR) this.#until = Infinity;
    if (this.#measuring) return;

    // Once the frame that shows the draw ends, its cost and hold are known.
    this.#measuring = true;
    this.clock.afterFrame((rendering) => {
      this.#measuring = false;
      const cost = this.#script + rendering;
      const now = this.clock.now();
      this.#until = cost < FLOOR ? -Infinity : now + HOLD * cost;
      if (!this.#pending) return;
      if (now >= this.#until) this.#flush();
      else this.#wait();
    });
  }
}
