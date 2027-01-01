// @vitest-environment happy-dom
import { flushSync, tick } from "svelte";
import { compile } from "svelte/compiler";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ChatView,
  Client,
  Intent,
  ModelChoiceOption,
} from "../../wasm/lexe_bot_wasm.js";
import { device } from "../lib/device.svelte";
import { connect, views } from "../lib/views.svelte";
import {
  BOX,
  boxCursorMargin,
  boxPlaceholder,
  boxSelection,
  boxText,
  fillBox,
  focusBox,
  selectInBox,
  typeInBox,
} from "../test/box";
import { render } from "../test/mount.svelte";
import { bay, birch } from "../test/privacy/data";
import Composer from "./Composer.svelte";
import { draftOf } from "./drafts.svelte";

// Node's, which the app's types leave out. Tests run in `web/`.
const fs = "node:fs";
const { readFileSync } = await import(/* @vite-ignore */ fs);

const chat: ChatView = {
  id: "c",
  home: "h",
  title: "Notes",
  model: null,
  run: "idle",
  model_quiet: false,
  cost: null,
  waiting_since: null,
  pending: false,
  held: true,
  browser: false,
  bot: null,
  level: null,
};

let sent: Intent[] = [];
beforeEach(() => {
  sent = [];
  const dispatch = (intent: Intent) => sent.push(intent);
  connect({ subscribe() {}, dispatch } as unknown as Client);
});
afterEach(() => {
  draftOf(null).clear();
  draftOf(chat.id).clear();
  views.models = [];
  device.setSendWith("enter");
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

/** A new chat's composer, its box, and a key pressed in the box. */
function show(props: { chat: ChatView | null } = { chat: null }) {
  const shown = render(Composer, props);
  const box = shown.target.querySelector<HTMLElement>(BOX)!;
  const press = (key: string, init: KeyboardEventInit = {}) => {
    const event = new KeyboardEvent("keydown", {
      key,
      bubbles: true,
      cancelable: true,
      ...init,
    });
    box.dispatchEvent(event);
    flushSync();
    return event;
  };
  return { ...shown, box, press };
}

/** The sends among the intents the composer dispatched. */
const sends = () => sent.filter((intent) => intent.kind === "send");

describe("the composer's box", () => {
  it("sends on Enter, and breaks the line on Shift+Enter at the cursor", () => {
    const { box, press } = show();
    fillBox(box, "Day one");
    selectInBox(box, 3);
    expect(press("Enter", { shiftKey: true }).defaultPrevented).toBe(true);
    expect(boxText(box)).toBe("Day\n one");
    expect(boxSelection(box)).toEqual([4, 4]);
    expect(sends()).toEqual([]);

    press("Enter");
    expect(sends()).toMatchObject([{ text: "Day\n one" }]);
    expect(boxText(box)).toBe("");
  });

  it("breaks the line on Enter and sends on Cmd+Enter or Ctrl+Enter, once chosen", () => {
    const { box, press } = show();
    // Chosen while the box is open, as in another tab.
    device.setSendWith("mod-enter");
    for (const mod of ["metaKey", "ctrlKey"]) {
      sent = [];
      fillBox(box, "Day one");
      selectInBox(box, 3);
      expect(press("Enter").defaultPrevented).toBe(true);
      expect(press("Enter", { shiftKey: true }).defaultPrevented).toBe(true);
      expect(boxText(box)).toBe("Day\n\n one");
      expect(boxSelection(box)).toEqual([5, 5]);
      expect(sends()).toEqual([]);

      expect(press("Enter", { [mod]: true }).defaultPrevented).toBe(true);
      expect(sends()).toMatchObject([{ text: "Day\n\n one" }]);
      expect(boxText(box)).toBe("");
    }
  });

  it("sends nothing for an Enter still held from a pick", () => {
    const { box, press } = show();
    fillBox(box, "Day one");
    expect(press("Enter", { repeat: true }).defaultPrevented).toBe(true);
    expect(boxText(box)).toBe("Day one");
    expect(sends()).toEqual([]);
  });

  it("draws bold and italics as typed, and sends the text as typed", () => {
    const { box, press } = show();
    const typed = "Make it **bold**, _then_ ***both***";
    fillBox(box, typed);
    const styled = [...box.querySelectorAll("strong, em")].map(
      (span) => `${span.tagName}:${span.textContent}`,
    );
    expect(styled).toEqual([
      "STRONG:bold",
      "EM:then",
      "EM:both",
      "STRONG:both",
    ]);

    press("Enter");
    expect(sends()).toMatchObject([{ text: typed }]);
  });

  it("continues a quote on a new line, and ends it on an empty one", () => {
    const { target, box, press } = show();
    const quoted = () =>
      [...target.querySelectorAll(".cm-line")].map((line) =>
        line.classList.contains("cm-md-quote"),
      );
    typeInBox(box, "> Quoted");
    expect(box.textContent).toBe("Quoted");
    press("Enter", { shiftKey: true });
    typeInBox(box, "still");
    expect(boxText(box)).toBe("> Quoted\n> still");
    expect(quoted()).toEqual([true, true]);

    press("Enter", { shiftKey: true });
    press("Enter", { shiftKey: true });
    typeInBox(box, "After");
    expect(quoted()).toEqual([true, true, false, false]);

    // Enter sends it as typed, from a quote too.
    selectInBox(box, 8);
    press("Enter");
    expect(sends()).toMatchObject([{ text: "> Quoted\n> still\n\nAfter" }]);
  });

  it("continues a quote on Enter, where Cmd+Enter was chosen to send", () => {
    const { box, press } = show();
    device.setSendWith("mod-enter");
    typeInBox(box, "> Quoted");
    press("Enter");
    typeInBox(box, "still");
    expect(boxText(box)).toBe("> Quoted\n> still");
    press("Enter");
    press("Enter");
    typeInBox(box, "After");
    press("Enter", { metaKey: true });
    expect(sends()).toMatchObject([{ text: "> Quoted\n> still\n\nAfter" }]);
  });

  it("continues a list on a new line, and ends it on an empty item", () => {
    const { target, box, press } = show();
    const breakLine = () => press("Enter", { shiftKey: true });
    typeInBox(box, "- One");
    expect(box.textContent).toBe("One");
    expect(target.querySelectorAll(".cm-md-bullet")).toHaveLength(1);
    breakLine();
    typeInBox(box, "Two");
    breakLine();
    breakLine();
    typeInBox(box, "1. First");
    breakLine();
    expect(boxText(box)).toBe("- One\n- Two\n\n1. First\n2. ");
    expect(target.querySelectorAll(".cm-md-number")[1]!.textContent).toBe(
      "2. ",
    );

    press("Backspace");
    // Tab goes to the next control, from a list too.
    expect(press("Tab").defaultPrevented).toBe(false);
    press("Enter");
    expect(sends()).toMatchObject([{ text: "- One\n- Two\n\n1. First" }]);
  });

  it("draws a line typed under a list's end as plain, as it looked", () => {
    const { target, box, press } = show();
    const type = (text: string) => {
      for (const key of text) typeInBox(box, key);
    };
    /** Whether each line is drawn in a list. */
    const listed = () =>
      [...target.querySelectorAll(".cm-line")].map((line) =>
        line.classList.contains("cm-md-contained"),
      );
    type("- line1");
    press("Enter", { shiftKey: true });
    press("Enter", { shiftKey: true });
    press("Backspace");
    expect(boxText(box)).toBe("- line1\n");
    expect(listed()).toEqual([true, false]);
    for (const key of "line2") {
      type(key);
      expect(listed()).toEqual([true, false]);
    }
    expect(boxText(box)).toBe("- line1\nline2");
    // Nor does a new line there start an item.
    press("Enter", { shiftKey: true });
    expect(boxText(box)).toBe("- line1\nline2\n");
  });

  it("removes a quote's marker on Backspace after it, with undo", () => {
    const { box, press } = show();
    const mod = /Mac/.test(navigator.platform) ? "metaKey" : "ctrlKey";
    typeInBox(box, "> > Quoted");
    selectInBox(box, 4);
    press("Backspace");
    expect(boxText(box)).toBe("> Quoted");
    press("Backspace", { shiftKey: true });
    expect(boxText(box)).toBe("Quoted");
    press("z", { [mod]: true });
    expect(boxText(box)).toBe("> > Quoted");
  });

  it("keeps the cursor and the keys out of a quote's markers", () => {
    const { box, press } = show();
    typeInBox(box, "> Quoted\n> still");
    selectInBox(box, 9);
    expect(boxSelection(box)).toEqual([11, 11]);
    press("ArrowLeft");
    expect(boxSelection(box)).toEqual([8, 8]);
    press("Delete");
    expect(boxText(box)).toBe("> Quotedstill");
  });

  it("leaves the Enter that ends a composition to the input method", () => {
    const { box, press } = show();
    fillBox(box, "日本");
    expect(press("Enter", { isComposing: true }).defaultPrevented).toBe(false);
    // Safari's, which comes once the composition has ended.
    expect(press("Enter", { keyCode: 229 }).defaultPrevented).toBe(false);
    expect(boxText(box)).toBe("日本");
    expect(sends()).toEqual([]);
  });

  it("breaks the line on Enter on a touch screen, which sends by its button", () => {
    vi.stubGlobal("matchMedia", (query: string) => ({
      matches: query === "(pointer: coarse)",
      addEventListener() {},
      removeEventListener() {},
    }));
    const { box, press } = show();
    fillBox(box, "Day one");
    press("Enter");
    expect(boxText(box)).toBe("Day one\n");
    expect(sends()).toEqual([]);
  });

  it("tells the core of typing, focus and taps, not of a draft put back", () => {
    const { box } = show();
    const told = () => sent.map((intent) => intent.kind);
    box.focus();
    box.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    typeInBox(box, "H");
    flushSync();
    expect(told()).toEqual(["focus", "tap", "typing"]);

    // A draft put back from outside, as a refused send or a rewind does.
    sent = [];
    draftOf(null).fill("Put back", []);
    flushSync();
    expect(boxText(box)).toBe("Put back");
    expect(told()).toEqual([]);
  });

  it("copies and cuts nothing without a selection, and the selection with one", async () => {
    const { box } = show();
    fillBox(box, "A line to keep");
    const clip = (type: "copy" | "cut") => {
      const clipboardData = new DataTransfer();
      box.dispatchEvent(
        new ClipboardEvent(type, { clipboardData, bubbles: true }),
      );
      flushSync();
      return clipboardData.getData("text/plain");
    };
    // Focused, as a copy finds it, for the editor's selection to be the
    // page's.
    await focusBox(box);
    expect([clip("copy"), clip("cut")]).toEqual(["", ""]);
    expect(boxText(box)).toBe("A line to keep");

    selectInBox(box, 7, 14);
    expect([clip("copy"), clip("cut")]).toEqual(["to keep", "to keep"]);
    expect(boxText(box)).toBe("A line ");
  });

  it("keeps a dropped file out of its text, for the chat to attach", async () => {
    const { box } = show();
    fillBox(box, "Here:");
    // As a drop carries it, which happy-dom's DragEvent can't.
    const drop = new Event("drop", { bubbles: true, cancelable: true });
    const files = [
      new File(["Its words"], "notes.txt", { type: "text/plain" }),
    ];
    const dataTransfer = { files, types: ["Files"], getData: () => "" };
    Object.defineProperty(drop, "dataTransfer", { value: dataTransfer });
    // The editor would read the file, then put its text in.
    const read = vi.spyOn(FileReader.prototype, "readAsText");
    const reached = vi.fn();
    document.body.addEventListener("drop", reached);
    box.dispatchEvent(drop);
    await new Promise((done) => setTimeout(done, 50));
    flushSync();
    document.body.removeEventListener("drop", reached);
    expect(read).not.toHaveBeenCalled();
    expect(boxText(box)).toBe("Here:");
    expect(reached).toHaveBeenCalledOnce();
  });

  it("is named by its label, and says its placeholder, which isn't its text", () => {
    const { box, set } = show();
    const label = document.getElementById(box.getAttribute("aria-labelledby")!);
    expect(label?.tagName).toBe("LABEL");
    expect(label?.textContent).toBe("Message");
    expect(boxPlaceholder(box)).toBe("Ask lexe.bot to do something");
    expect(box.textContent).toBe("");

    set({ chat });
    expect(boxPlaceholder(box)).toBe("Reply to lexe.bot");
    expect(box.textContent).toBe("");
  });

  it("starts each draft's undo afresh", () => {
    const { box, set, press } = show();
    const mod = /Mac/.test(navigator.platform) ? "metaKey" : "ctrlKey";
    const undo = () => press("z", { [mod]: true });
    typeInBox(box, "For a new chat");
    flushSync();
    undo();
    expect(boxText(box)).toBe("");
    typeInBox(box, "For a new chat");
    flushSync();

    set({ chat });
    typeInBox(box, "For this one");
    flushSync();
    undo();
    undo();
    expect(boxText(box)).toBe("");

    set({ chat: null });
    undo();
    expect(boxText(box)).toBe("For a new chat");
  });

  it("scrolls the cursor just into view, as a text area does", () => {
    const { box } = show();
    expect(boxCursorMargin(box)).toEqual({ x: 0, y: 0 });
  });

  // An editor turns these off; the text area had the browser's defaults.
  it("is checked, corrected and capitalized, with writing suggestions", () => {
    const { box } = show();
    expect(box.getAttribute("spellcheck")).toBe("true");
    expect(box.getAttribute("autocorrect")).toBe("on");
    expect(box.getAttribute("autocapitalize")).toBe("sentences");
    expect(box.getAttribute("writingsuggestions")).toBe("true");
  });
});

describe("a choice of model in a chat whose home offers them", () => {
  /** What the home offers: Birch at once, and Bay once confirmed. */
  const option = (
    model: string,
    level: "tee" | "zdr",
    warns: boolean,
  ): ModelChoiceOption => ({
    model,
    level,
    warns,
    seen: `seen-${model}`,
    unavailable: null,
  });

  /** The composer of that chat, once the model `name` is picked in it. */
  async function pick(name: string) {
    views.models = [birch, bay];
    const page = show({
      chat: {
        ...chat,
        model: birch.id,
        model_choices: [
          option(birch.id, "tee", false),
          option(bay.id, "zdr", true),
        ],
      },
    });
    const button = page.target.querySelector<HTMLButtonElement>(
      '[aria-label^="Model: "]',
    )!;
    button.click();
    await vi.waitFor(() =>
      expect(document.activeElement?.role).toBe("menuitemradio"),
    );
    [...page.target.querySelectorAll<HTMLElement>("[role=menuitemradio]")]
      .find((row) => row.querySelector(".name")?.textContent === name)!
      .click();
    return { ...page, button };
  }

  it("focuses the box", async () => {
    const { box } = await pick(birch.name);
    await vi.waitFor(() => expect(document.activeElement).toBe(box));
    expect(sent).toMatchObject([
      { kind: "choose_model", model: birch.id, warning: "none" },
      { kind: "focus" },
    ]);
  });

  it("leaves the focus where its warning does, once confirmed", async () => {
    const { button, control, click } = await pick(bay.name);
    await vi.waitFor(() =>
      expect(document.activeElement).toBe(control("Cancel")),
    );
    click("Switch model");
    // For a focus of the box, which would come after the dialog closes.
    await tick();
    await tick();
    expect(document.activeElement).toBe(button);
    expect(sent).toMatchObject([
      { kind: "choose_model", model: bay.id, warning: "confirmed" },
    ]);
  });
});

describe("the composer's box, drawn by its stylesheet", () => {
  /**
   * The composer's own stylesheet, which tests otherwise leave out, with the
   * page's corner radius and its colours for a quote and for text.
   */
  function styled() {
    const path = "src/chat/Composer.svelte";
    const { css } = compile(readFileSync(path, "utf8"), { filename: path });
    const style = document.head.appendChild(document.createElement("style"));
    style.textContent = `:root { --radius: 10px; --text-2: #555; --text-strong: #111; }\n${css!.code}`;
    return show();
  }
  afterEach(() => {
    document.head.querySelector("style:last-of-type")?.remove();
  });

  // happy-dom leaves out `inherit`, by which the editor takes the page's
  // font, so the pictures compared in a browser check that.
  it("lays out its text as the text area did: unpadded, wrapped alike", async () => {
    const { target, box } = styled();
    box.focus();
    const editor = target.querySelector(".cm-editor")!;
    await vi.waitFor(() => expect(editor.classList).toContain("cm-focused"));
    const style = (selector: string) =>
      getComputedStyle(target.querySelector(selector)!);
    const content = style(".cm-content");
    const line = style(".cm-line");
    expect({
      content: [content.paddingTop, content.paddingLeft],
      line: [line.paddingLeft, line.paddingRight],
      wrap: [content.whiteSpace, content.overflowWrap, content.wordBreak],
      outline: style(".cm-editor").outlineStyle,
    }).toEqual({
      content: ["0px", "0px"],
      line: ["0px", "0px"],
      wrap: ["pre-wrap", "break-word", "normal"],
      outline: "none",
    });
  });

  it("lets no line break at a hidden mark", () => {
    const { target, box } = styled();
    fillBox(box, "Has **two balconies**.");
    const beside = target.querySelectorAll(".cm-widgetBuffer");
    expect(beside.length).toBeGreaterThan(0);
    for (const image of beside)
      expect(getComputedStyle(image).position).toBe("absolute");
  });

  // happy-dom can't draw a gradient, which a quote's bars are, so the
  // pictures compared in a browser check those.
  it("sets a quote's lines in by their depth, in a quote's colour", () => {
    const { target, box } = styled();
    fillBox(box, "> > Quoted\n\nAfter");
    const [line, , after] = target.querySelectorAll(".cm-line");
    const { paddingLeft, color, minHeight } = getComputedStyle(line!);
    expect(paddingLeft).toContain("2 * calc(3px");
    // A line of nothing but hidden markers keeps its height.
    expect(minHeight).toBe("1lh");
    expect(color).not.toBe(getComputedStyle(after!).color);
  });

  it("gives an item's marker a quote's colour only inside the quote", () => {
    const { target, box } = styled();
    const colors = (text: string, marker: string) => {
      fillBox(box, text);
      return [marker, ".cm-md-quote"].map(
        (shown) => getComputedStyle(target.querySelector(shown)!).color,
      );
    };
    for (const [typed, marker] of [
      ["- ", ".cm-md-bullet"],
      ["1. ", ".cm-md-number"],
    ] as const) {
      const [within, quote] = colors(`> ${typed}a`, marker);
      expect(within).toBe(quote);
      const [around, inner] = colors(`${typed}> a`, marker);
      expect(around).not.toBe(inner);
    }
  });

  // happy-dom can't lay out a bullet or a number beside its text, so the
  // pictures compared in a browser check where they are.
  it("has a bullet take no room in its line", () => {
    const { target, box } = styled();
    fillBox(box, "- One\n  - Two");
    const bullets = [...target.querySelectorAll(".cm-md-bullet")];
    const drawn = bullets.map((bullet) => {
      const { display, position, listStyleType } = getComputedStyle(bullet);
      return [display, position, listStyleType];
    });
    expect(drawn.map(([display, position]) => [display, position])).toEqual([
      ["list-item", "absolute"],
      ["list-item", "absolute"],
    ]);
    expect(drawn[1]![2]).toBe("circle");
  });

  // happy-dom can't compute a phone's limit, six lines in `lh`, nor the
  // height rounded to whole pixels by `calc-size()`, so the pictures
  // compared in a browser check those.
  it("grows with its text, up to its height, then scrolls", () => {
    const { target, box } = styled();
    const editor = target.querySelector<HTMLElement>(".cm-editor")!;
    const scroller = target.querySelector<HTMLElement>(".cm-scroller")!;
    expect(getComputedStyle(editor).maxHeight).toBe("224px");
    expect(getComputedStyle(scroller).overflowY).toBe("auto");
    // Within the text area's rounded corners, which clip a scrolled draft,
    // but for the left ones, which would clip a quote's bar.
    const { borderTopRightRadius, borderBottomLeftRadius } =
      getComputedStyle(scroller);
    expect(borderTopRightRadius).toBe("10px");
    expect(borderBottomLeftRadius).toBe("0px");

    // No height set by code, long or short: the stylesheet fits its text.
    fillBox(box, Array(100).fill("A line").join("\n"));
    flushSync();
    expect([editor.style.height, scroller.style.height]).toEqual(["", ""]);
    fillBox(box, "");
    flushSync();
    expect([editor.style.height, scroller.style.height]).toEqual(["", ""]);
  });
});
