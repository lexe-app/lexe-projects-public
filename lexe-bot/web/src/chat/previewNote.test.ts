// @vitest-environment happy-dom

// A preview's note shows whole where it fits on its box's one line, and
// follows the box as it changes size; where it doesn't fit, a list shows an
// entry to a line, and a sentence wraps.

import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PreviewNote as Note } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import PreviewNote from "./PreviewNote.svelte";

const LISTS: Note = {
  text: "Emails the 8 guests: a@x.example, b@x.example, c@x.example and 5 more",
  list: {
    lead: "Emails the 8 guests:",
    items: ["a@x.example", "b@x.example", "c@x.example", "and 5 more"],
  },
};
const SENTENCE: Note = {
  text: "Emails your answer to the organizer, amy@example.com",
  list: null,
};

/** A character's width here, and the note's box's: happy-dom lays out none. */
const CHAR = 10;
let room = 0;

/** Tells each observer that its boxes changed size, as a browser would. */
let resized: (() => void)[] = [];

function resize(width: number) {
  room = width;
  for (const tell of resized) tell();
  flushSync();
}

beforeEach(() => {
  resized = [];
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(told: () => void) {
        resized.push(told);
      }
      observe() {}
      disconnect() {}
    },
  );
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
    function (this: Element) {
      const line = this.getAttribute("data-text");
      return new DOMRect(0, 0, line === null ? room : line.length * CHAR, 20);
    },
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("a preview's note", () => {
  const whole = LISTS.text.length * CHAR;

  it("shows whole where it fits on one line", () => {
    room = whole;
    const { target, text, lines } = render(PreviewNote, { note: LISTS });
    expect(lines()).toEqual([LISTS.text]);
    expect(text()).toBe(LISTS.text);
    expect(target.querySelector("li")).toBe(null);
  });

  it("shows its list an entry to a line where it doesn't fit", () => {
    room = whole - 1;
    const { target, text, lines } = render(PreviewNote, { note: LISTS });
    const entries = () =>
      [...target.querySelectorAll("li")].map((li) => li.textContent);
    expect(lines()).toEqual([LISTS.list?.lead]);
    expect(entries()).toEqual(LISTS.list?.items);
    // Said once, not whole as well.
    expect(text()).not.toContain(LISTS.text);

    // It follows its box.
    resize(whole);
    expect(lines()).toEqual([LISTS.text]);
    expect(entries()).toEqual([]);
    resize(whole / 2);
    expect(entries()).toEqual(LISTS.list?.items);
  });

  it("wraps as a sentence where it lists nothing", () => {
    room = CHAR;
    const { target, text, lines } = render(PreviewNote, { note: SENTENCE });
    expect(lines()).toEqual([SENTENCE.text]);
    expect(text()).toBe(SENTENCE.text);
    expect(target.querySelector("li")).toBe(null);
  });
});
