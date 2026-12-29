// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import shapes from "./edit.shapes.json";
import {
  isWindows,
  mended,
  readText,
  settleCaret,
  toBox,
  toFile,
} from "./edit.svelte";

describe("the text in a box, as browsers part its lines", () => {
  /** Each: what the box holds, as HTML or as nodes, and its lines' text. */
  it.each<
    [name: string, holds: string | (() => (Node | string)[]), text: string]
  >([
    ["nothing", "", ""],
    ["text alone", "one\n\ntwo", "one\n\ntwo"],
    ["text with a last line end", "one\ntwo\n", "one\ntwo"],
    ["text with an empty last line", "one\ntwo\n\n", "one\ntwo\n"],
    ["a line end alone", "\n", ""],
    ["a <br> between texts", "one<br>two<br><br>three", "one\ntwo\n\nthree"],
    ["a last <br>", "one<br>", "one"],
    ["a last <br> after a <br>", "one<br><br>", "one\n"],
    ["a last <br> after a line end", "one\n<br>", "one\n"],
    [
      "a last <br> with an empty text after it",
      () => ["one", document.createElement("br"), ""],
      "one",
    ],
    [
      "a <div> for each line",
      "one<div>two</div><div>three</div>",
      "one\ntwo\nthree",
    ],
    [
      "an empty line between <div>s",
      "<div>one</div><div><br></div><div>two</div>",
      "one\n\ntwo",
    ],
    ["an empty last <div>", "one<div>two</div><div><br></div>", "one\ntwo\n"],
    ["two empty last <div>s", "a<div><br></div><div><br></div>", "a\n\n"],
    ["one empty <div>", "<div><br></div>", ""],
    ["an empty first <div>", "<div><br></div><div>x</div>", "\nx"],
    ["text after a <div>", "<div>one</div>two", "one\ntwo"],
    ["a <div> after a line end", "one\n<div>x</div>", "one\nx"],
    ["a <div> that ends in a <br>", "<div>a<br></div>", "a"],
    ["a <div> with a <br> between texts", "<div>a<br>b</div>", "a\nb"],
  ])("%s", (_, holds, text) => {
    const box = document.createElement("pre");
    if (typeof holds === "string") box.innerHTML = holds;
    else box.append(...holds());
    expect(readText(box)).toBe(text);
  });

  // What the boxes of Chromium 161, WebKit 27.2 and Firefox 162 held after
  // keys, pastes and undos, each with the lines that showed in it, as measured
  // from where the engine drew them.
  it.each(shapes)(
    "is the lines $engine shows: case $case, $step",
    ({ start, html, lines }) => {
      const box = document.createElement("pre");
      box.innerHTML = html;
      const shown = lines.join("\n");
      expect(readText(box)).toBe(shown);
      const end = start.endsWith("\n") ? "\n" : "";
      expect(mended(readText(box), start)).toBe(shown + end);
    },
  );
});

describe("Windows' line ends", () => {
  it("are a text's only if all of its line ends are", () => {
    expect(isWindows("a\r\nb")).toBe(true);
    expect(isWindows("\r\n\r\n")).toBe(true);
    for (const text of ["", "a", "a\nb", "\na\r\n", "a\r\nb\nc", "a\r\n\nb"]) {
      expect(isWindows(text), JSON.stringify(text)).toBe(false);
    }
  });

  it("aren't those of a text with a lone \\r", () => {
    for (const text of ["a\r\nb\rc", "a\r\n\r", "\ra\r\n", "a\r\r\nb"]) {
      expect(isWindows(text), JSON.stringify(text)).toBe(false);
    }
  });

  it("are plain ones in the box, and mixed ones stay", () => {
    expect(toBox("a\r\nb\r\n")).toBe("a\nb\n");
    expect(toBox("a\r\nb\nc")).toBe("a\r\nb\nc");
    expect(toBox("a\r\nb\rc")).toBe("a\r\nb\rc");
  });
});

describe("a byte-order mark", () => {
  it("isn't in the box", () => {
    expect(toBox("\ufeffa\n")).toBe("a\n");
    expect(toBox("\ufeffa\r\nb\r\n")).toBe("a\nb\n");
    expect(toBox("\ufeff")).toBe("");
  });
});

describe("the last line end", () => {
  it("comes back to a text that had one", () => {
    expect(mended("a\nb", "a\n")).toBe("a\nb\n");
    // An empty last line is a line of its own.
    expect(mended("a\nb\n", "a\n")).toBe("a\nb\n\n");
  });

  it("isn't put where there was none", () => {
    expect(mended("a\nb", "a")).toBe("a\nb");
    expect(mended("a\nb\n", "a")).toBe("a\nb\n");
    expect(mended("a", "")).toBe("a");
  });

  it("is all that is left of a text whose box was emptied", () => {
    const box = document.createElement("pre");
    expect(readText(box)).toBe("");
    expect(mended(readText(box), "a\n")).toBe("\n");
    expect(mended(readText(box), "a")).toBe("");
  });
});

describe("a caret at the end of a text node", () => {
  /** The nodes of a box in the page: each a text, or a `<br>` for null. */
  function nodesOf(...nodes: (string | null)[]) {
    const box = document.body.appendChild(document.createElement("pre"));
    box.append(...nodes.map((text) => text ?? document.createElement("br")));
    return box.childNodes;
  }
  const caret = () => {
    const selection = getSelection()!;
    return [selection.focusNode, selection.focusOffset];
  };

  it("goes to the start of the text node after it, if it is after a line end", () => {
    const [one, two] = nodesOf("one\n", "two\n");
    getSelection()!.collapse(one, 4);
    settleCaret();
    expect(caret()).toEqual([two, 0]);
    expect(getSelection()!.isCollapsed).toBe(true);
  });

  it.each<[string, (string | null)[], number, number]>([
    ["it is after no line end", ["one", "two"], 0, 3],
    ["it is before the node's end", ["one\n", "two"], 0, 3],
    ["no node follows", ["one\n"], 0, 4],
    ["what follows is no text", ["one\n", null, "two"], 0, 4],
    ["it is at the next node's start already", ["one\n", "two"], 1, 0],
  ])("stays where %s", (_, nodes, index, offset) => {
    const node = nodesOf(...nodes)[index];
    getSelection()!.collapse(node, offset);
    settleCaret();
    expect(caret()).toEqual([node, offset]);
  });

  it("stays as the end of what is selected", () => {
    const [one] = nodesOf("one\n", "two");
    getSelection()!.setBaseAndExtent(one, 1, one, 4);
    settleCaret();
    expect(caret()).toEqual([one, 4]);
    expect(getSelection()!.anchorOffset).toBe(1);
  });
});

describe("the text as the file is to have it", () => {
  // The cases of the core's own test of its save, in `files/saves.rs`.
  it.each([
    // Every line of the file's ends in CRLF.
    ["a\r\nb\r\n", "a\nc\nb\n", "a\r\nc\r\nb\r\n"],
    ["a\r\nb", "a\r\nc\nd\re", "a\r\nc\r\nd\r\ne"],
    // Mixed, line feeds alone, or none.
    ["a\r\nb\nc", "a\nb\r\nd", "a\nb\r\nd"],
    ["a\r\nb\rc", "a\nd", "a\nd"],
    ["a\nb", "a\nc\n", "a\nc\n"],
    ["a", "a\nb\r\n", "a\nb\r\n"],
    ["", "a\n", "a\n"],
    // The byte-order mark, dropped and kept.
    ["\ufeffa\n", "b\n", "\ufeffb\n"],
    ["\ufeffa\n", "\ufeffb\n", "\ufeffb\n"],
    ["\ufeffa\r\n", "b\nc", "\ufeffb\r\nc"],
    ["\ufeffa", "", "\ufeff"],
    ["a", "b", "b"],
  ])("over %j, %j is %j", (was, text, whole) => {
    expect(toFile(text, was)).toBe(whole);
  });
});
