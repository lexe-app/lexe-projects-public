// @vitest-environment happy-dom
import { history, standardKeymap, undo } from "@codemirror/commands";
import {
  EditorSelection,
  EditorState,
  type StateCommand,
} from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import {
  breakContainedLine,
  deleteMarker,
  markerKeymap,
  outsideMarkers,
} from "./containerKeys";
import { messageLanguage } from "./messageLanguage";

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

describe("a new line in a quote", () => {
  it("starts with the markers of the line it leaves", () => {
    expect(run(breakContainedLine, "> a¦")).toBe("> a\n> ¦");
    expect(run(breakContainedLine, "> a¦b")).toBe("> a\n> ¦b");
    expect(run(breakContainedLine, "> > a¦")).toBe("> > a\n> > ¦");
    expect(run(breakContainedLine, "> a\n>b¦")).toBe("> a\n>b\n>¦");
    // In place of the selection, as any typing.
    expect(run(breakContainedLine, "> a¦b¦c")).toBe("> a\n> ¦c");
  });

  it("goes on with it before and inside a number", () => {
    expect(run(breakContainedLine, "> ¦1. a")).toBe("> \n> ¦1. a");
    expect(run(breakContainedLine, "> 1¦. a")).toBe("> 1\n> ¦. a");
    expect(run(breakContainedLine, "> 1.¦ a")).toBe("> 1.\n> ¦ a");
  });

  it("ends the quote on a line of markers alone", () => {
    expect(run(breakContainedLine, "> a\n> ¦")).toBe("> a\n\n¦");
    expect(run(breakContainedLine, "> a\n> ¦\n> b")).toBe("> a\n\n¦\n> b");
  });

  it("ends the innermost quote of nested ones", () => {
    expect(run(breakContainedLine, "> > a\n> > ¦")).toBe("> > a\n> \n> ¦");
  });

  it("is an ordinary one elsewhere", () => {
    for (const marked of ["a¦", ">a¦", ">:(¦", "¦> a", "> a\nb¦"])
      expect(run(breakContainedLine, marked)).toBe(false);
  });
});

describe("a new line in a list", () => {
  const broken = (marked: string) => run(breakContainedLine, marked);

  it("starts the next item, its marker as the last was typed", () => {
    expect(broken("- a¦")).toBe("- a\n- ¦");
    expect(broken("*  a¦b")).toBe("*  a\n*  ¦b");
    expect(broken("3) a¦")).toBe("3) a\n4) ¦");
    expect(broken("01. a¦")).toBe("01. a\n02. ¦");
    expect(broken("999999999. a¦")).toBe("999999999. a\n999999999. ¦");
    expect(broken("-\n  a¦")).toBe("-\n  a\n- ¦");
    // From an item's later line, and in place of a selection.
    expect(broken("- a\n  b¦")).toBe("- a\n  b\n- ¦");
    expect(broken("- a¦b¦c")).toBe("- a\n- ¦c");
    // An item whose text is before the cursor's line's end is not empty.
    expect(broken("- ¦a")).toBe("- \n- ¦a");
    // A no-break space is text.
    expect(broken("- ¦\u00a0")).toBe("- \n- ¦\u00a0");
    expect(broken("- ¦\n  \u00a0")).toBe("- \n- ¦\n  \u00a0");
  });

  it("starts it in the same list and quote", () => {
    expect(broken("- a\n  - b¦")).toBe("- a\n  - b\n  - ¦");
    expect(broken("- 1. b¦")).toBe("- 1. b\n  2. ¦");
    expect(broken("> - a¦")).toBe("> - a\n> - ¦");
    expect(broken("- > a¦")).toBe("- > a\n  > ¦");
    // Before and inside a number, those are what the number is in.
    expect(broken("- ¦1. a")).toBe("- \n- ¦1. a");
    expect(broken("- 1¦. a")).toBe("- 1\n- ¦. a");
    expect(broken("> - ¦1. a")).toBe("> - \n> - ¦1. a");
  });

  it("raises the items after it that counted up from it", () => {
    expect(broken("1. a¦\n2. b\n3. c")).toBe("1. a\n2. ¦\n3. b\n4. c");
    expect(broken("1. a¦\n2. b\n7. c")).toBe("1. a\n2. ¦\n3. b\n7. c");
    expect(broken("1. a¦\n1. b")).toBe("1. a\n2. ¦\n1. b");
    expect(broken("1. a¦\n   - x\n2. b")).toBe("1. a\n2. ¦\n   - x\n3. b");
  });

  it("raises them to the end of a long text just made", () => {
    const list = (from: number, to: number) =>
      Array.from(
        { length: to - from + 1 },
        (_, i) => `${from + i}. ${"item ".repeat(7)}`,
      );
    const before = ["1. a¦", ...list(2, 2_000)].join("\n");
    const after = ["1. a", "2. ¦", ...list(3, 2_001)].join("\n");
    expect(broken(before) === after).toBe(true);
  });

  it("lowers them where it replaces items, with no zero added", () => {
    const breakOver = "7. a¦\n8. b\n9. c¦\n10. d";
    expect(broken(breakOver)).toBe("7. a\n8. ¦\n9. d");
    expect(broken("07. a¦\n08. b¦\n09. c")).toBe("07. a\n08. ¦\n09. c");
  });

  it("moves in what is under a number that gains a digit", () => {
    expect(broken("8. a¦\n9. b\n   - c\n10. d")).toBe(
      "8. a\n9. ¦\n10. b\n    - c\n11. d",
    );
    expect(broken("9. a¦\n   - b")).toBe("9. a\n10. ¦\n    - b");
  });

  it("ends the list on an item of its marker alone", () => {
    expect(broken("- a\n- ¦")).toBe("- a\n\n¦");
    expect(broken("1. ¦")).toBe("\n¦");
    expect(broken("- a\n- ¦\n- b")).toBe("- a\n\n¦\n- b");
    // In a quote, the quote goes on.
    expect(broken("> - a\n> - ¦")).toBe("> - a\n> \n> ¦");
    // But not on one with text below.
    expect(broken("- ¦\n  a")).toBe("- \n- ¦\n  a");
  });

  it("moves a nested item of its marker alone out a level", () => {
    expect(broken("- a\n  - b\n  - ¦")).toBe("- a\n  - b\n- ¦");
    expect(broken("1. a\n   - b\n   - ¦\n2. c")).toBe(
      "1. a\n   - b\n2. ¦\n3. c",
    );
    expect(broken("> - a\n>   - b\n>   - ¦")).toBe("> - a\n>   - b\n> - ¦");
    expect(broken("- - ¦")).toBe("- ¦");
  });

  it("is an ordinary one elsewhere", () => {
    for (const marked of [
      "-a¦",
      "¦- a",
      "1¦. a",
      "- a\n\nb¦",
      "- a\nb¦",
      "---¦",
    ])
      expect(broken(marked)).toBe(false);
  });

  it("is as on text after a marker with no space yet", () => {
    for (const marked of ["-¦", "1.¦", "- a\n*¦", "a\n\n2)¦"])
      expect(broken(marked)).toBe(false);
    // Text in an item or a quote, which goes on with that.
    expect(broken("- -¦")).toBe("- -\n- ¦");
    expect(broken("> 1.¦")).toBe("> 1.\n> ¦");
  });
});

describe("Backspace after a quote's markers", () => {
  it("removes the innermost", () => {
    expect(run(deleteMarker, "> ¦a")).toBe("¦a");
    expect(run(deleteMarker, "> > ¦a")).toBe("> ¦a");
    // A quote in the quote above, a list and a line of markers alone all
    // leave that quote without the marker.
    expect(run(deleteMarker, "> a\n> > ¦b")).toBe("> a\n> ¦b");
    expect(run(deleteMarker, "> a\n> ¦- b")).toBe("> a\n¦- b");
    expect(run(deleteMarker, "> a\n> ¦")).toBe("> a\n¦");
    expect(run(deleteMarker, "> a\n>\n> ¦b")).toBe("> a\n>\n¦b");
  });

  it("joins a line that would stay in the quote to the one above", () => {
    expect(run(deleteMarker, "> a\n> ¦b")).toBe("> a¦b");
    expect(run(deleteMarker, "> a\n>¦b")).toBe("> a¦b");
    expect(run(deleteMarker, "> > a\n> > ¦b")).toBe("> > a¦b");
    // With fewer markers than the quotes it is in.
    expect(run(deleteMarker, "> > a\n> ¦b")).toBe("> > a¦b");
    expect(run(deleteMarker, "x\n\n> a\n> ¦b\n> c")).toBe("x\n\n> a¦b\n> c");
  });

  it("is an ordinary one elsewhere", () => {
    for (const marked of ["> a¦", ">¦ a", "¦> a", ">¦a", "> ¦a¦", "a¦"])
      expect(run(deleteMarker, marked)).toBe(false);
  });
});

describe("Backspace after an item's marker", () => {
  const deleted = (marked: string) => run(deleteMarker, marked);

  it("removes it, and the number with it", () => {
    expect(deleted("- ¦a")).toBe("¦a");
    expect(deleted("12. ¦a")).toBe("¦a");
    expect(deleted("-   ¦a")).toBe("¦a");
    expect(deleted("> - ¦a")).toBe("> ¦a");
    expect(deleted("- - ¦a")).toBe("- ¦a");
    expect(deleted("- a\n- ¦b\n- c")).toBe("- a\n¦b\n- c");
    expect(deleted("- a\n  - ¦b")).toBe("- a\n  ¦b");
  });

  it("takes a line under the item's first out of it", () => {
    expect(deleted("- a\n  ¦b")).toBe("- a\n¦b");
    expect(deleted("- a\n\n  ¦b")).toBe("- a\n\n¦b");
    // A line of a quote in the item would stay in that, and joins the one above.
    expect(deleted("- > a\n  > ¦b")).toBe("- > a¦b");
  });

  it("takes the marker before a number, from just before that", () => {
    expect(deleted("- ¦1. a")).toBe("¦1. a");
    expect(deleted("> ¦1. a")).toBe("¦1. a");
    expect(deleted("x\n\n- ¦1. a")).toBe("x\n\n¦1. a");
    // With the number's own indentation, which alone may be there.
    expect(deleted("- a\n   ¦1. b")).toBe("- a\n¦1. b");
    expect(deleted("  ¦1. a")).toBe("¦1. a");
  });

  it("is an ordinary one after a marker with no space yet", () => {
    for (const marked of ["-¦", "1.¦", "- -¦", "> *¦", "- a\n  - b\n  -¦"])
      expect(deleted(marked)).toBe(false);
  });

  it("is an ordinary one elsewhere", () => {
    for (const marked of ["- a¦", "1¦. a", "¦1. a", "1.¦ a", "-a¦", "---¦"])
      expect(deleted(marked)).toBe(false);
  });
});

describe("the keys and the selection around markers", () => {
  let view: EditorView | undefined;
  afterEach(() => view?.destroy());

  /** An editor of `marked`, as `stateOf` reads it. */
  function show(marked: string): EditorView {
    view?.destroy();
    const { doc, selection } = stateOf(marked);
    const keys = keymap.of(markerKeymap(standardKeymap));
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

  it("keep a deletion to the line's start, or a word's, to its text", () => {
    const keys = markerKeymap(standardKeymap);
    const toLineStart = keys.find(({ mac }) => mac === "Mod-Backspace")!.run!;
    for (const [start, left] of [
      ["- ab¦c", "- ¦c"],
      ["> ab¦c", "> ¦c"],
      ["- a\n  b¦c", "- a\n  ¦c"],
      ["> - ab¦c", "> - ¦c"],
      // A number is text.
      ["1. ab¦c", "¦c"],
      ["> 1. ab¦c", "> ¦c"],
      ["> 1¦. a", "> ¦. a"],
      ["ab¦c", "¦c"],
    ] as const) {
      toLineStart(show(start));
      expect(marked()).toBe(left);
      undo(view!);
      expect(marked()).toBe(start);
    }
    // Two spaces after the marker, of which the second is text.
    expect(press(">  ¦a", "C-Backspace")).toBe("> ¦a");
    expect(press("> ab¦", "C-Backspace")).toBe("> ¦");
    // Just after the markers, one goes, or the line joins the one above.
    expect(press("> > a\n> > ¦b", "C-Backspace")).toBe("> > a¦b");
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

  it("keep out of an item's bullet and indentation, not its number", () => {
    for (const at of [0, 1, 2]) expect(select("- a", at)).toBe("- ¦a");
    expect(select("- a\n  b", 4)).toBe("- a\n  ¦b");
    expect(select("- a\n  - b", 5)).toBe("- a\n  - ¦b");
    for (const at of [0, 1, 2, 3])
      expect(select("1. a", at)).toBe(
        `${"1. a".slice(0, at)}¦${"1. a".slice(at)}`,
      );
    expect(select("- 1. a", 0)).toBe("- ¦1. a");
    expect(press("- a¦", "Home")).toBe("- ¦a");
  });

  it("step past a bullet, and through a number, with the arrows", () => {
    expect(press("- a\n- ¦b", "ArrowLeft")).toBe("- a¦\n- b");
    expect(press("- a¦\n- b", "ArrowRight")).toBe("- a\n- ¦b");
    expect(press("1. a\n2. ¦b", "ArrowLeft")).toBe("1. a\n2.¦ b");
    expect(press("- a\n  ¦1. b", "ArrowLeft")).toBe("- a¦\n  1. b");
    expect(press("- ¦a", "ArrowLeft")).toBe("- ¦a");
    // Past a bare one too, which the cursor can't stand before.
    expect(press("a\n\n-¦", "ArrowLeft")).toBe("a\n¦\n-");
  });

  it("join an item to the one above from its end, without its marker", () => {
    expect(press("- a¦\n- b", "Delete")).toBe("- a¦b");
    expect(press("1. a¦\n2. b", "Delete")).toBe("1. a¦b");
  });

  it("step back over a new item, its raised numbers too", () => {
    show("1. a¦\n2. b");
    breakContainedLine(view!);
    expect(marked()).toBe("1. a\n2. ¦\n3. b");
    undo(view!);
    expect(marked()).toBe("1. a¦\n2. b");
  });
});
