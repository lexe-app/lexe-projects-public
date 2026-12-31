// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { compile } from "svelte/compiler";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatView, Client, Intent } from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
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

describe("the composer's box, drawn by its stylesheet", () => {
  /**
   * The composer's own stylesheet, which tests otherwise leave out, with the
   * page's corner radius.
   */
  function styled() {
    const path = "src/chat/Composer.svelte";
    const { css } = compile(readFileSync(path, "utf8"), { filename: path });
    const style = document.head.appendChild(document.createElement("style"));
    style.textContent = `:root { --radius: 10px; }\n${css!.code}`;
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

  // happy-dom can't compute a phone's limit, six lines in `lh`, nor the
  // height rounded to whole pixels by `calc-size()`, so the pictures
  // compared in a browser check those.
  it("grows with its text, up to its height, then scrolls", () => {
    const { target, box } = styled();
    const editor = target.querySelector<HTMLElement>(".cm-editor")!;
    const scroller = target.querySelector<HTMLElement>(".cm-scroller")!;
    expect(getComputedStyle(editor).maxHeight).toBe("224px");
    expect(getComputedStyle(scroller).overflowY).toBe("auto");
    // Within the text area's rounded corners, which clip a scrolled draft.
    expect(getComputedStyle(scroller).borderTopLeftRadius).toBe("10px");

    // No height set by code, long or short: the stylesheet fits its text.
    fillBox(box, Array(100).fill("A line").join("\n"));
    flushSync();
    expect([editor.style.height, scroller.style.height]).toEqual(["", ""]);
    fillBox(box, "");
    flushSync();
    expect([editor.style.height, scroller.style.height]).toEqual(["", ""]);
  });
});
