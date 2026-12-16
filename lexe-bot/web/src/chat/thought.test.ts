// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "../test/mount.svelte";
import Thought from "./Thought.svelte";

/** The box's height, in px. */
const BOX = 300;

/**
 * Lays the box out, which happy-dom doesn't: it shows `BOX` px of a text as
 * tall as `grow` last made it, and opens at its top.
 */
let grow: (height: number) => void;

beforeEach(() => {
  let height = 0;
  const observers = new Set<() => void>();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(readonly report: () => void) {}
      observe() {
        observers.add(this.report);
        this.report();
      }
      disconnect() {
        observers.delete(this.report);
      }
    },
  );
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(BOX);
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(
    () => Math.max(height, BOX),
  );
  let top = 0;
  Object.defineProperty(HTMLElement.prototype, "scrollTop", {
    configurable: true,
    get: () => top,
    set: (to: number) => {
      top = Math.min(Math.max(to, 0), Math.max(height - BOX, 0));
    },
  });
  grow = (to) => {
    height = to;
    for (const report of observers) report();
  };
});

afterEach(() => {
  vi.restoreAllMocks();
  Reflect.deleteProperty(HTMLElement.prototype, "scrollTop");
  vi.unstubAllGlobals();
});

function open(streaming: boolean) {
  const { target, set } = render(Thought, { blocks: [], streaming, key: "t" });
  const box = target.querySelector<HTMLElement>(".thought")!;
  const scroll = (to: number) => {
    box.scrollTop = to;
    box.dispatchEvent(new Event("scroll"));
  };
  /** How far the box's end is from its text's. */
  const left = () => box.scrollHeight - box.scrollTop - BOX;
  return { box, set, scroll, left };
}

describe("an opened thought", () => {
  it("follows its text's end while the agent thinks", () => {
    const { set, left } = open(true);
    grow(200);
    expect(left()).toBe(0);
    grow(900);
    expect(left()).toBe(0);

    // The last words, drawn as the thought ends, too.
    set({ streaming: false });
    grow(1000);
    expect(left()).toBe(0);
  });

  it("follows text that came before its last scroll was reported", () => {
    const { box, left } = open(true);
    grow(900);
    vi.spyOn(box, "scrollHeight", "get").mockReturnValue(1500);
    box.dispatchEvent(new Event("scroll"));
    expect(left()).toBe(600);
    grow(1500);
    expect(left()).toBe(0);
  });

  it("stays where the user scrolls up, until they are back at its end", () => {
    const { box, scroll, left } = open(true);
    grow(900);
    scroll(100);
    grow(1200);
    expect(box.scrollTop).toBe(100);

    scroll(900);
    grow(1500);
    expect(left()).toBe(0);
  });

  it("starts at its top once the agent is done", () => {
    grow(900);
    const { box } = open(false);
    expect(box.scrollTop).toBe(0);
  });

  it("fades at an end that has more", () => {
    grow(900);
    const { box, scroll } = open(false);
    const fades = () => {
      flushSync();
      return ["above", "below"].filter((end) => box.classList.contains(end));
    };
    expect(fades()).toEqual(["below"]);
    scroll(100);
    expect(fades()).toEqual(["above", "below"]);
    scroll(600);
    expect(fades()).toEqual(["above"]);
    grow(200);
    scroll(0);
    expect(fades()).toEqual([]);
  });
});
