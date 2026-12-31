// @vitest-environment happy-dom
import { history, standardKeymap, undo } from "@codemirror/commands";
import { ensureSyntaxTree } from "@codemirror/language";
import {
  EditorSelection,
  EditorState,
  type StateCommand,
} from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { messageLanguage } from "./messageLanguage";
import {
  breakQuoteLine,
  deleteQuoteMarker,
  outsideMarkers,
  quotedLines,
  quoteKeymap,
} from "./quotes";

/** The text `marked`, its selection where its one or two `¦` stand. */
function stateOf(marked: string): EditorState {
  const parts = marked.split("¦");
  const anchor = parts[0]!.length;
  const head = parts.length > 2 ? anchor + parts[1]!.length : anchor;
  return EditorState.create({
    doc: parts.join(""),
    selection: EditorSelection.single(anchor, head),
    extensions: [messageLanguage],
  });
}

/** What `command` makes of `marked`, or false where it leaves it to others. */
function run(command: StateCommand, marked: string): string | false {
  let state = stateOf(marked);
  const ran = command({ state, dispatch: (tr) => (state = tr.state) });
  if (!ran) return false;
  const { head } = state.selection.main;
  return `${state.sliceDoc(0, head)}¦${state.sliceDoc(head)}`;
}

/** `doc`'s lines in quotes, from a parse of all of it. */
function quotedIn(doc: string) {
  const state = EditorState.create({ doc, extensions: [messageLanguage] });
  const tree = ensureSyntaxTree(state, doc.length, 5_000)!;
  return { state, lines: quotedLines(state, undefined, tree) };
}

/** The depth of each of `doc`'s lines in quotes. */
function depths(doc: string): number[] {
  const { state, lines } = quotedIn(doc);
  return Array.from(
    { length: state.doc.lines },
    (_, i) =>
      lines.find(({ from }) => from === state.doc.line(i + 1).from)?.depth ?? 0,
  );
}

// The app's types leave out Node's, so import `node:fs` by a name they
// can't see. Tests run in `web/`.
const fs = "node:fs";
const { readFileSync } = await import(/* @vite-ignore */ fs);
/** Quotes as a person might type them, which the core's tests read too. */
const quotes = JSON.parse(readFileSync("../fixtures/quotes.json", "utf8")) as {
  cases: { typed: string; quotes: string }[];
};

/** `doc` with each of its quotes in `<q>`, and each line's markers in `<m>`. */
function quoted(doc: string): string {
  const { state, lines } = quotedIn(doc);
  let tagged = "";
  let depth = 0;
  for (let n = 1; n <= state.doc.lines + 1; n++) {
    const line = n <= state.doc.lines ? state.doc.line(n) : null;
    const found = lines.find(({ from }) => from === line?.from);
    const next = found?.depth ?? 0;
    tagged += "</q>".repeat(Math.max(depth - next, 0));
    if (!line) break;
    if (n > 1) tagged += "\n";
    tagged += "<q>".repeat(Math.max(next - depth, 0));
    const end = found?.marks.at(-1) ?? line.from;
    if (end > line.from) tagged += `<m>${state.sliceDoc(line.from, end)}</m>`;
    tagged += state.sliceDoc(end, line.to);
    depth = next;
  }
  return tagged;
}

describe("the box's quotes", () => {
  // The editor has only "\n" for a line break.
  it.each(quotes.cases)(
    "are what a sent message shows, the core's: %j",
    (shared) => {
      expect(quoted(shared.typed)).toBe(shared.quotes.replace(/\r\n/g, "\n"));
    },
  );
});

describe("a quote", () => {
  it("starts with a `>` and a space, unlike any other `>`", () => {
    expect(depths("> a")).toEqual([1]);
    expect(depths("> ")).toEqual([1]);
    for (const typed of [">a", ">5 items", ">:(", ">", ">\ta"])
      expect(depths(typed)).toEqual([0]);
  });

  it("takes in later lines as CommonMark does", () => {
    // With no space, with no marker, and one past a blank line.
    expect(depths("> a\n>b\nc\n\nd")).toEqual([1, 1, 1, 0, 0]);
    expect(depths("a\n> b\n>\n> c")).toEqual([0, 1, 1, 1]);
  });

  it("ends where a list, a heading or code starts, as the core ends it", () => {
    for (const next of ["- b", "- ", "2. b", "# b", "```"])
      expect(depths(`> a\n${next}`)).toEqual([1, 0]);
    // Four columns in, a `>` is text: here, in the quote's paragraph.
    const line = (typed: string) => quotedLines(stateOf(typed))[1];
    expect(line("> a\n   > b")?.marks).toEqual([9]);
    expect(line("> a\n    > b")?.marks).toEqual([]);
    expect(depths("> \n    > b")).toEqual([1, 0]);
    // A link's definition is a paragraph like any other.
    expect(depths("> [a]: https://a.example\nb")).toEqual([1, 1]);
  });

  it("nests in other quotes only", () => {
    expect(depths("> > a")).toEqual([2]);
    expect(depths("> >a")).toEqual([1]);
    expect(depths(">> a")).toEqual([0]);
    expect(depths("- > a")).toEqual([0]);
    expect(depths("> - > a")).toEqual([1]);
  });

  it("nests ten deep, and no deeper", () => {
    expect(depths(`${"> ".repeat(10)}a`)).toEqual([10]);
    const deeper = stateOf(`${"> ".repeat(11)}a`);
    const [line] = quotedLines(deeper);
    expect([line!.depth, line!.marks.length]).toEqual([10, 10]);
  });
});

describe("a new line in a quote", () => {
  it("starts with the markers of the line it leaves", () => {
    expect(run(breakQuoteLine, "> a¦")).toBe("> a\n> ¦");
    expect(run(breakQuoteLine, "> a¦b")).toBe("> a\n> ¦b");
    expect(run(breakQuoteLine, "> > a¦")).toBe("> > a\n> > ¦");
    expect(run(breakQuoteLine, "> a\n>b¦")).toBe("> a\n>b\n>¦");
    // In place of the selection, as any typing.
    expect(run(breakQuoteLine, "> a¦b¦c")).toBe("> a\n> ¦c");
  });

  it("ends the quote on a line of markers alone", () => {
    expect(run(breakQuoteLine, "> a\n> ¦")).toBe("> a\n\n¦");
    expect(run(breakQuoteLine, "> a\n> ¦\n> b")).toBe("> a\n\n¦\n> b");
    // What is typed next is outside it.
    expect(depths("> a\n\nb")).toEqual([1, 0, 0]);
  });

  it("ends the innermost quote of nested ones", () => {
    expect(run(breakQuoteLine, "> > a\n> > ¦")).toBe("> > a\n> \n> ¦");
    expect(depths("> > a\n> \n> b")).toEqual([2, 1, 1]);
  });

  it("is an ordinary one elsewhere", () => {
    for (const marked of ["a¦", ">a¦", ">:(¦", "- > a¦", "¦> a", "> a\nb¦"])
      expect(run(breakQuoteLine, marked)).toBe(false);
  });
});

describe("Backspace after a quote's markers", () => {
  it("removes the innermost", () => {
    expect(run(deleteQuoteMarker, "> ¦a")).toBe("¦a");
    expect(run(deleteQuoteMarker, "> > ¦a")).toBe("> ¦a");
    // A quote in the quote above, a list and a line of markers alone all
    // leave that quote without the marker.
    expect(run(deleteQuoteMarker, "> a\n> > ¦b")).toBe("> a\n> ¦b");
    expect(run(deleteQuoteMarker, "> a\n> ¦- b")).toBe("> a\n¦- b");
    expect(run(deleteQuoteMarker, "> a\n> ¦")).toBe("> a\n¦");
    expect(run(deleteQuoteMarker, "> a\n>\n> ¦b")).toBe("> a\n>\n¦b");
  });

  it("joins a line that would stay in the quote to the one above", () => {
    expect(run(deleteQuoteMarker, "> a\n> ¦b")).toBe("> a¦b");
    expect(run(deleteQuoteMarker, "> a\n>¦b")).toBe("> a¦b");
    expect(run(deleteQuoteMarker, "> > a\n> > ¦b")).toBe("> > a¦b");
    // With fewer markers than the quotes it is in.
    expect(run(deleteQuoteMarker, "> > a\n> ¦b")).toBe("> > a¦b");
    expect(run(deleteQuoteMarker, "x\n\n> a\n> ¦b\n> c")).toBe(
      "x\n\n> a¦b\n> c",
    );
  });

  it("is an ordinary one elsewhere", () => {
    for (const marked of ["> a¦", ">¦ a", "¦> a", ">¦a", "> ¦a¦", "a¦"])
      expect(run(deleteQuoteMarker, marked)).toBe(false);
  });
});

describe("the keys and the selection around a quote's markers", () => {
  let view: EditorView | undefined;
  afterEach(() => view?.destroy());

  /** An editor of `marked`, as `stateOf` reads it. */
  function show(marked: string): EditorView {
    view?.destroy();
    const { doc, selection } = stateOf(marked);
    const keys = keymap.of(quoteKeymap(standardKeymap));
    const extensions = [messageLanguage, outsideMarkers, history(), keys];
    view = new EditorView({
      state: EditorState.create({ doc, selection, extensions }),
    });
    return view;
  }

  /** The editor's text, with its selection as `stateOf` reads it. */
  function marked(): string {
    const { state } = view!;
    const { from, to, empty } = state.selection.main;
    const before = `${state.sliceDoc(0, from)}¦`;
    const selected = empty ? "" : `${state.sliceDoc(from, to)}¦`;
    return before + selected + state.sliceDoc(to);
  }

  /** What pressing `keys` in turn makes of `start`; "S-" holds Shift. */
  function press(start: string, ...keys: string[]): string {
    const { contentDOM } = show(start);
    for (const pressed of keys) {
      const shiftKey = pressed.startsWith("S-");
      const ctrlKey = pressed.includes("C-");
      const key = pressed.replace("S-", "").replace("C-", "");
      const init = { key, shiftKey, ctrlKey, bubbles: true, cancelable: true };
      contentDOM.dispatchEvent(new KeyboardEvent("keydown", init));
    }
    return marked();
  }

  /** Where a move to `anchor` and `head` in `doc` leaves the selection. */
  function select(
    doc: string,
    anchor: number,
    head = anchor,
    userEvent = "select",
  ): string {
    show(`${doc}¦`).dispatch({ selection: { anchor, head }, userEvent });
    return marked();
  }

  it("keep the cursor after the markers", () => {
    for (const at of [0, 1, 2, 3]) expect(select("> > a", at)).toBe("> > ¦a");
    expect(select("a\n> b", 2)).toBe("a\n> ¦b");
    expect(select(">:(", 0)).toBe("¦>:(");
    expect(press("> one¦", "Home")).toBe("> ¦one");
    expect(press("> ¦one", "Home")).toBe("> ¦one");
    expect(press("> o¦n¦e", "C-Home")).toBe("> ¦one");
    // An edit before them makes them markers.
    expect(press("x¦> one", "Backspace")).toBe("> ¦one");
  });

  it("keep the column that Up and Down go by", () => {
    const { state } = show("> a\n\nb¦");
    const head = EditorSelection.cursor(0, 1, undefined, 40);
    const tr = state.update({ selection: EditorSelection.create([head]) });
    expect(tr.newSelection.main.head).toBe(2);
    expect(tr.newSelection.main.goalColumn).toBe(40);
  });

  it("keep a selection's ends after the markers, or take them in whole", () => {
    // From the line above, and back from the line's own text.
    expect(select("a\n> b", 0, 2)).toBe("¦a\n> ¦b");
    expect(select("a\n> b", 5, 2)).toBe("a\n> ¦b¦");
    expect(press("> ab¦", "S-Home")).toBe("> ¦ab¦");
    expect(press("> ¦ab", "S-Home")).toBe("> ¦ab");
    // All of the text, but for a drag over it.
    expect(press("> a\n> b¦", "C-a")).toBe("¦> a\n> b¦");
    expect(select("> a", 0, 3, "select.pointer")).toBe("> ¦a¦");
  });

  it("go to the line above from a quoted line's start, in one press", () => {
    for (const held of ["", "C-"]) {
      expect(press("> a\n> > ¦b", `${held}ArrowLeft`)).toBe("> a¦\n> > b");
      expect(press("> a\n> ¦b", `S-${held}ArrowLeft`)).toBe("> a¦\n> ¦b");
      expect(press("> ¦a", `${held}ArrowLeft`)).toBe("> ¦a");
      expect(press("> ¦a", `S-${held}ArrowLeft`)).toBe("> ¦a");
    }
    // Onto a line with nothing but markers, and off it.
    expect(press("> a\n> \n> ¦b", "ArrowLeft")).toBe("> a\n> ¦\n> b");
    expect(press("> a\n> ¦\n> b", "ArrowLeft")).toBe("> a¦\n> \n> b");
    // From within the text, and from a selection, as ever.
    expect(press("> ab¦", "ArrowLeft")).toBe("> a¦b");
    expect(press("> a\n> ¦b¦", "ArrowLeft")).toBe("> a\n> ¦b");
    expect(press("> a\n> b¦", "S-ArrowLeft", "ArrowLeft")).toBe("> a\n> ¦b");
  });

  it("go to the next line's text from a line's end, in one press", () => {
    for (const held of ["", "C-"]) {
      expect(press("a¦\n> > b", `${held}ArrowRight`)).toBe("a\n> > ¦b");
      expect(press("a¦\n> b", `S-${held}ArrowRight`)).toBe("a¦\n> ¦b");
    }
  });

  it("take a line out of its quote before joining it to the one above", () => {
    expect(press("a\n\n> ¦b", "Backspace")).toBe("a\n\n¦b");
    expect(press("a\n\n> ¦b", "Backspace", "Backspace")).toBe("a\n¦b");
    expect(press("> > ¦b", "C-Backspace")).toBe("> ¦b");
  });

  it("join a quote's line to the one above in one press, with undo", () => {
    expect(press("> a\n> ¦b", "Backspace")).toBe("> a¦b");
    undo(view!);
    expect(marked()).toBe("> a\n> ¦b");
    expect(press("> a\n> ¦b", "C-Backspace")).toBe("> a¦b");
  });

  it("leave no marker in a line that a deletion joins", () => {
    for (const held of ["", "C-"]) {
      expect(press("> a¦\n> > b", `${held}Delete`)).toBe("> a¦b");
      expect(press("> a¦\nb", `${held}Delete`)).toBe("> a¦b");
    }
    expect(press("> a¦b\n> c", "Delete")).toBe("> a¦\n> c");
    expect(press("> a¦", "Delete")).toBe("> a¦");
    expect(press("> a\n> ¦b", "S-ArrowLeft", "Backspace")).toBe("> a¦b");
  });

  it("nest a quote where a marker is typed at its start", () => {
    show("> ¦a");
    for (const typed of [">", " "]) {
      view!.dispatch(view!.state.replaceSelection(typed));
    }
    expect(marked()).toBe("> > ¦a");
  });

  it("step back through the same text", () => {
    press("> ¦a", "Backspace");
    expect(marked()).toBe("¦a");
    undo(view!);
    expect(marked()).toBe("> ¦a");
  });
});
