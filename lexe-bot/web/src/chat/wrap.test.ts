// @vitest-environment happy-dom

// A Wrap button: on a reply's code block, before Copy, and under a tool
// call's output, beside "Show all". It shows only where a line is too long
// for its box, or while the lines wrap; it wraps that box alone; and the
// box keeps it as its block leaves the list and comes back.

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Block, BlockContent, MdBlock } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import BlockView from "./BlockView.svelte";
import { expanded } from "./expanded.svelte";
import ToolCall from "./ToolCall.svelte";

/** A box's width here, and a character's: happy-dom lays nothing out. */
const BOX = 600;
const CHAR = 10;
let box = BOX;

/** A command wider than a box. */
const LONG =
  "curl -fsSL https://lexe.example/install.sh | sh -s -- --home cloud --channel nightly --yes";

/** An observer of sizes, which tells its boxes' only when `layOut` says. */
class FakeObserver {
  static all = new Set<FakeObserver>();
  readonly boxes = new Set<Element>();

  constructor(private readonly told: ResizeObserverCallback) {
    FakeObserver.all.add(this);
  }

  observe(target: Element) {
    this.boxes.add(target);
  }

  unobserve(target: Element) {
    this.boxes.delete(target);
  }

  disconnect() {
    this.boxes.clear();
  }

  tell() {
    const entries = [...this.boxes].map((target) => ({ target }));
    this.told(
      entries as ResizeObserverEntry[],
      this as unknown as ResizeObserver,
    );
  }
}

/**
 * Lays the page out, as a browser would once the DOM is up to date: each
 * observer sees its boxes.
 */
function layOut() {
  flushSync();
  for (const observer of FakeObserver.all) observer.tell();
  flushSync();
}

/** Everything that some observer watches. */
const watched = () => [...FakeObserver.all].flatMap((o) => [...o.boxes]);

// A `pre` is as wide as its longest line while its lines scroll, and as its
// box once they wrap.
beforeEach(() => {
  vi.stubGlobal("ResizeObserver", FakeObserver);
  Object.defineProperty(HTMLPreElement.prototype, "clientWidth", {
    configurable: true,
    get: () => box,
  });
  Object.defineProperty(HTMLPreElement.prototype, "scrollWidth", {
    configurable: true,
    get(this: HTMLPreElement) {
      if (this.classList.contains("wrap")) return box;
      const lines = (this.textContent ?? "").split("\n");
      return Math.max(box, ...lines.map((line) => line.length * CHAR));
    },
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  Reflect.deleteProperty(HTMLPreElement.prototype, "clientWidth");
  Reflect.deleteProperty(HTMLPreElement.prototype, "scrollWidth");
  FakeObserver.all.clear();
  expanded.clear();
  box = BOX;
});

const code = (text: string): MdBlock => ({ kind: "code", lang: "sh", text });

/** Block `key`, a reply of `markdown`, still coming if `streaming`. */
const reply = (markdown: MdBlock[], streaming = false, key = "r"): Block => ({
  key,
  at: null,
  content: {
    kind: "assistant",
    node: "n1",
    markdown,
    streaming,
    model: "m",
    branches: null,
  },
});

const props = (block: Block) => ({
  block,
  chat: "c1",
  running: false,
  endsTurn: true,
  effectsAfter: () => [],
});

/** The code blocks in `target`, each with its buttons that show. */
function codeBlocks(target: Element) {
  return [...target.querySelectorAll(".code-block")].map((block) => ({
    pre: block.querySelector("pre")!,
    shown: [...block.querySelectorAll("button")]
      .filter((button) => !button.hidden)
      .map((button) => button.textContent),
    wrap: block.querySelector<HTMLButtonElement>("button.wrap")!,
    copy: block.querySelector<HTMLButtonElement>("button.copy")!,
  }));
}

describe("a reply's code block", () => {
  it("offers Wrap, before Copy, only where a line is too long", () => {
    const { target } = render(
      BlockView,
      props(reply([code("ls ~/notes"), code(`ls\n${LONG}`)])),
    );
    layOut();
    const [short, long] = codeBlocks(target);
    expect(short.shown).toEqual(["Copy"]);
    expect(long.shown).toEqual(["Wrap", "Copy"]);
    expect(long.wrap.getAttribute("aria-pressed")).toBe("false");
    expect(long.wrap.getAttribute("aria-label")).toBe("Wrap long lines");
  });

  it("wraps its block's lines, then lets them scroll again", () => {
    const { target } = render(
      BlockView,
      props(reply([code(LONG), code(`echo ${LONG}`)])),
    );
    layOut();
    const [first, second] = codeBlocks(target);

    first.wrap.click();
    layOut();
    expect(first.pre.classList).toContain("wrap");
    // No line is too long now, and the button stays, on.
    expect(codeBlocks(target)[0].shown).toEqual(["Wrap", "Copy"]);
    expect(first.wrap.getAttribute("aria-pressed")).toBe("true");
    // The other block is as it was.
    expect(second.pre.classList).not.toContain("wrap");
    expect(second.wrap.getAttribute("aria-pressed")).toBe("false");

    first.wrap.click();
    layOut();
    expect(first.pre.classList).not.toContain("wrap");
    expect(first.wrap.getAttribute("aria-pressed")).toBe("false");
    expect(codeBlocks(target)[0].shown).toEqual(["Wrap", "Copy"]);
  });

  it("offers Wrap as the box grows or shrinks past its longest line", () => {
    const { target } = render(BlockView, props(reply([code(LONG)])));
    layOut();
    expect(codeBlocks(target)[0].shown).toEqual(["Wrap", "Copy"]);

    box = 2_000;
    layOut();
    expect(codeBlocks(target)[0].shown).toEqual(["Copy"]);
    box = BOX;
    layOut();
    expect(codeBlocks(target)[0].shown).toEqual(["Wrap", "Copy"]);

    // Wrapped, it stays however wide the box.
    codeBlocks(target)[0].wrap.click();
    box = 2_000;
    layOut();
    expect(codeBlocks(target)[0].shown).toEqual(["Wrap", "Copy"]);
  });

  it("copies the same text from a wrapped block", async () => {
    const written: string[] = [];
    vi.spyOn(navigator.clipboard, "writeText").mockImplementation(
      async (text) => {
        written.push(text);
      },
    );
    const { target } = render(BlockView, props(reply([code(`${LONG}\n`)])));
    layOut();
    const [block] = codeBlocks(target);
    block.wrap.click();
    block.copy.click();
    await vi.waitFor(() => expect(written).toEqual([`${LONG}\n`]));
  });

  it("stays wrapped as its reply streams, watching only the code shown", () => {
    const { target, set } = render(
      BlockView,
      props(reply([code("ls"), code(LONG)], true)),
    );
    layOut();
    codeBlocks(target)[1].wrap.click();

    // The streaming block is drawn anew, as it grows and once it is done.
    set({ block: reply([code("ls"), code(`${LONG}\nmore`)], true) });
    layOut();
    set({ block: reply([code("ls"), code(`${LONG}\nmore`)]) });
    layOut();
    const [, grown] = codeBlocks(target);
    expect(grown.pre.textContent).toBe(`${LONG}\nmore`);
    expect(grown.pre.classList).toContain("wrap");
    expect(grown.shown).toEqual(["Wrap", "Copy"]);
    expect(watched()).toEqual([...target.querySelectorAll(".code-block code")]);
  });

  it("stays wrapped as its reply leaves the list and comes back", () => {
    const block = reply([code("ls"), code(LONG)]);
    const show = () => {
      const target = document.body.appendChild(document.createElement("div"));
      const shown = mount(BlockView, { target, props: props(block) });
      flushSync();
      layOut();
      return { target, leave: () => unmount(shown) };
    };

    const first = show();
    codeBlocks(first.target)[1].wrap.click();
    first.leave();
    // It watches nothing it showed.
    expect(watched()).toEqual([]);

    const again = show();
    const [short, long] = codeBlocks(again.target);
    expect(long.pre.classList).toContain("wrap");
    expect(long.wrap.getAttribute("aria-pressed")).toBe("true");
    expect(long.shown).toEqual(["Wrap", "Copy"]);
    expect(short.pre.classList).not.toContain("wrap");
    again.leave();
  });
});

describe("a tool call's output", () => {
  type Call = Extract<BlockContent, { kind: "tool_call" }>;

  /** The card of a command that printed `output`, opened, as block `key`. */
  function card(output: string, key = "call") {
    const content: Call = {
      kind: "tool_call",
      node: "n",
      name: "shell",
      title: { action: "Ran", detail: "cat notes.txt" },
      repeats: null,
      input: JSON.stringify({ command: "cat notes.txt" }),
      status: "done",
      exit_code: null,
      working_since: null,
      output: [{ kind: "text", text: output }],
      watch: false,
      branches: null,
    };
    const shown = render(ToolCall, { key, chat: "c", content });
    shown.target.querySelector<HTMLElement>(".toggle")?.click();
    flushSync();
    layOut();
    const pre = () => shown.target.querySelector("pre.output")!;
    /** The buttons under the output. */
    const under = () =>
      [...shown.target.querySelectorAll(".more button")].map((button) =>
        button.textContent?.trim(),
      );
    const wrap = () =>
      [...shown.target.querySelectorAll<HTMLElement>(".more button")].find(
        (button) => button.textContent?.trim() === "Wrap",
      );
    return { ...shown, pre, under, wrap };
  }

  it("offers Wrap under it only where a line is too long", () => {
    expect(card("ideas.md\ntodo.md").under()).toEqual([]);
    const long = card(`total 8\n${LONG}`, "long");
    expect(long.under()).toEqual(["Wrap"]);
    expect(long.wrap()?.getAttribute("aria-label")).toBe("Wrap long lines");
    expect(long.wrap()?.getAttribute("aria-pressed")).toBe("false");
  });

  it("wraps its lines, then lets them scroll again", () => {
    const long = card(LONG);
    long.wrap()?.click();
    layOut();
    expect(long.pre().classList).toContain("wrap");
    expect(long.wrap()?.getAttribute("aria-pressed")).toBe("true");

    long.wrap()?.click();
    layOut();
    expect(long.pre().classList).not.toContain("wrap");
    expect(long.under()).toEqual(["Wrap"]);
  });

  it("offers Wrap once Show all shows a line too long", () => {
    const lines = [...Array(20).keys()].map((i) => `line ${i}`);
    lines[15] = LONG;
    const cut = card(lines.join("\n"));
    expect(cut.under()).toEqual(["Show all 20 lines"]);

    cut.click("Show all 20 lines");
    layOut();
    expect(cut.under()).toEqual(["Show less", "Wrap"]);
    cut.click("Show less");
    layOut();
    expect(cut.under()).toEqual(["Show all 20 lines"]);
  });

  it("stays wrapped as its card leaves the list and comes back", () => {
    const content: Call = {
      kind: "tool_call",
      node: "n",
      name: "shell",
      title: { action: "Ran", detail: "cat notes.txt" },
      repeats: null,
      input: JSON.stringify({ command: "cat notes.txt" }),
      status: "done",
      exit_code: null,
      working_since: null,
      output: [{ kind: "text", text: LONG }],
      watch: false,
      branches: null,
    };
    const show = () => {
      const target = document.body.appendChild(document.createElement("div"));
      const shown = mount(ToolCall, {
        target,
        props: { key: "call", chat: "c", content },
      });
      flushSync();
      layOut();
      return { target, leave: () => unmount(shown) };
    };

    const first = show();
    first.target.querySelector<HTMLElement>(".toggle")?.click();
    flushSync();
    layOut();
    first.target.querySelector<HTMLElement>(".more button")?.click();
    flushSync();
    first.leave();
    expect(watched()).toEqual([]);

    const again = show();
    expect(again.target.querySelector("pre.output")?.classList).toContain(
      "wrap",
    );
    const wrap = again.target.querySelector(".more button");
    expect(wrap?.textContent?.trim()).toBe("Wrap");
    expect(wrap?.getAttribute("aria-pressed")).toBe("true");
    again.leave();
  });
});
