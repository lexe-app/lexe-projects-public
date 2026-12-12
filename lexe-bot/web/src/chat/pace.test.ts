import { describe, expect, it } from "vitest";
import { type Clock, FLOOR, Pacer } from "./pace";

/** A clock that moves only when told: by a draw, a wait, or a frame. */
class FakeClock implements Clock {
  time = 0;
  #timers: { at: number; run: () => void }[] = [];
  #frames: ((rendering: number) => void)[] = [];

  now(): number {
    return this.time;
  }

  later(run: () => void, ms: number): () => void {
    const timer = { at: this.time + ms, run };
    this.#timers.push(timer);
    return () => {
      this.#timers = this.#timers.filter((t) => t !== timer);
    };
  }

  afterFrame(run: (rendering: number) => void): void {
    this.#frames.push(run);
  }

  /** Ends the frame, whose rendering takes `rendering` ms. */
  frame(rendering = 0): void {
    this.time += rendering;
    const frames = this.#frames;
    this.#frames = [];
    for (const run of frames) run(rendering);
  }

  /** Waits `ms`, running each timer as it comes due. */
  wait(ms: number): void {
    const end = this.time + ms;
    for (;;) {
      const next = this.#timers
        .filter((t) => t.at <= end)
        .sort((a, b) => a.at - b.at)[0];
      if (!next) break;
      this.#timers = this.#timers.filter((t) => t !== next);
      this.time = Math.max(this.time, next.at);
      next.run();
    }
    this.time = end;
  }
}

/** A pacer whose draws each take `script` ms, and what it drew, and when. */
function paced(script: number) {
  const clock = new FakeClock();
  const drawn: { text: string; at: number }[] = [];
  const pacer = new Pacer<string>((text) => {
    drawn.push({ text, at: clock.time });
    clock.time += script;
  }, clock);
  return { clock, drawn, pacer };
}

describe("Pacer", () => {
  it("draws each text at once if drawing costs under the floor", () => {
    // Under the floor between them: half each, in script and rendering.
    const { clock, drawn, pacer } = paced(FLOOR / 2 - 1);
    for (let i = 0; i < 20; i++) {
      pacer.update(`text ${i}`, true);
      clock.frame(FLOOR / 2);
      clock.wait(5);
    }
    expect(drawn.map((d) => d.text)).toEqual(
      Array.from({ length: 20 }, (_, i) => `text ${i}`),
    );
  });

  it("draws nothing for four times a draw's cost after it", () => {
    // 50 ms of script and 150 of rendering: 200 ms.
    const { clock, drawn, pacer } = paced(50);
    pacer.update("text 0", true);
    clock.frame(150);
    const ended = clock.time;
    for (let i = 1; i <= 15; i++) {
      clock.wait(50);
      pacer.update(`text ${i}`, true);
    }
    expect(clock.time - ended).toBe(750);
    expect(drawn.map((d) => d.text)).toEqual(["text 0"]);

    clock.wait(50);
    expect(drawn.map((d) => d.text)).toEqual(["text 0", "text 15"]);
    expect(drawn[1].at - ended).toBe(800);
  });

  it("holds the next draw while one whose script passes the floor shows", () => {
    const { clock, drawn, pacer } = paced(200);
    pacer.update("text 0", true);
    pacer.update("text 1", true);
    clock.wait(1000);
    expect(drawn.map((d) => d.text)).toEqual(["text 0"]);

    clock.frame(0);
    const ended = clock.time;
    clock.wait(800);
    expect(drawn.map((d) => d.text)).toEqual(["text 0", "text 1"]);
    expect(drawn[1].at - ended).toBe(800);
  });

  it("draws the stream's end at once", () => {
    const { clock, drawn, pacer } = paced(200);
    pacer.update("text 0", true);
    clock.frame(0);
    clock.wait(10);
    pacer.update("text 1", true);
    pacer.update("text 2", false);
    expect(drawn.map((d) => d.text)).toEqual(["text 0", "text 2"]);

    // Nothing held is drawn after it.
    clock.frame(0);
    clock.wait(10_000);
    expect(drawn.map((d) => d.text)).toEqual(["text 0", "text 2"]);
  });

  it("draws the latest text once the hold has passed", () => {
    const { clock, drawn, pacer } = paced(100);
    pacer.update("text 0", true);
    clock.frame(0);
    for (let i = 1; i <= 3; i++) {
      clock.wait(10);
      pacer.update(`text ${i}`, true);
    }
    clock.wait(10_000);
    expect(drawn.map((d) => d.text)).toEqual(["text 0", "text 3"]);
  });

  it("draws nothing held once stopped", () => {
    const { clock, drawn, pacer } = paced(100);
    pacer.update("text 0", true);
    clock.frame(0);
    pacer.update("text 1", true);
    pacer.stop();
    clock.wait(10_000);
    expect(drawn.map((d) => d.text)).toEqual(["text 0"]);
  });
});
