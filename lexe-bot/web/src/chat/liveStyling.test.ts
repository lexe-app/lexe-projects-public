// @vitest-environment happy-dom
import { ensureSyntaxTree } from "@codemirror/language";
import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { containedLines } from "./containers";
import { HOLD_MS, liveStyles, liveStyling } from "./liveStyling";
import { messageLanguage } from "./messageLanguage";

/** `doc`, parsed whole, with the selection from `anchor` to `head`. */
function stateOf(doc: string, anchor: number, head = anchor): EditorState {
  const state = EditorState.create({
    doc,
    selection: EditorSelection.single(anchor, head),
    extensions: [messageLanguage, liveStyling],
  });
  ensureSyntaxTree(state, doc.length, 5_000);
  return state;
}

/**
 * `state`'s text as the editor draws it: each styled span in its tag, each
 * mark that shows in `<faint>`, each hidden one left out, an item's bullet as
 * `•`, or `◦` in another list, and its number in `<n>`. A line in quotes and
 * lists starts with a `|` for each bar, and a `_` for each list it is set in
 * by.
 */
function drawn(state: EditorState, focused = true): string {
  const { doc } = state;
  const opens = new Map<number, string[]>();
  const closes = new Map<number, string[]>();
  const hidden: [number, number][] = [];
  liveStyles(state, focused).decorations.between(
    0,
    doc.length,
    (from, to, { spec }) => {
      if (spec.attributes && from === to) {
        const { style } = spec.attributes;
        const [, items] = style.match(/--indent: .*?(\d+) \* var\(--item\)/);
        const bars = style.split("var(--quote-bar)").length - 1;
        opens.set(from, ["|".repeat(bars) + "_".repeat(Number(items))]);
        return;
      }
      if (spec.widget) {
        const bullet = spec.widget.nested ? "◦" : "•";
        opens.set(from, [...(opens.get(from) ?? []), bullet]);
      }
      const tag =
        spec.tagName ??
        (spec.class?.startsWith("cm-md-number")
          ? "n"
          : spec.class
            ? "faint"
            : null);
      if (!tag) return void hidden.push([from, to]);
      opens.set(from, [...(opens.get(from) ?? []), `<${tag}>`]);
      closes.set(to, [`</${tag}>`, ...(closes.get(to) ?? [])]);
    },
  );
  let shown = "";
  for (let at = 0; at <= doc.length; at++) {
    shown += [...(closes.get(at) ?? []), ...(opens.get(at) ?? [])].join("");
    if (
      at < doc.length &&
      !hidden.some(([from, to]) => at >= from && at < to)
    ) {
      shown += doc.sliceString(at, at + 1);
    }
  }
  return shown;
}

/**
 * `state`'s text with each span the editor styles in its tag, `<em>` or
 * `<strong>`, its marks inside; the places of the marks it hides away from
 * the cursor, but for those of quotes and lists; and the places of those the
 * core drops from such spans: one at each end of emphasis, two of strong
 * emphasis.
 */
function found(state: EditorState) {
  const { doc } = state;
  const opens = new Map<number, string[]>();
  const closes = new Map<number, string[]>();
  const hidden: number[] = [];
  const dropped: number[] = [];
  const markers = [...containedLines(state).values()].flatMap((line) => {
    const end = line.markers.at(-1)?.to;
    return end === undefined ? [] : [{ from: line.from, to: end }];
  });
  liveStyles(state, false).decorations.between(
    0,
    doc.length,
    (from, to, { spec }) => {
      const tag = spec.tagName;
      if (!tag) {
        if (spec.attributes) return;
        if (markers.some((m) => m.from <= from && to <= m.to)) return;
        for (let at = from; at < to; at++) hidden.push(at);
        return;
      }
      opens.set(from, [...(opens.get(from) ?? []), `<${tag}>`]);
      closes.set(to, [`</${tag}>`, ...(closes.get(to) ?? [])]);
      const marks = tag === "strong" ? 2 : 1;
      for (let i = 0; i < marks; i++) dropped.push(from + i, to - marks + i);
    },
  );
  let tagged = "";
  for (let at = 0; at <= doc.length; at++) {
    tagged += [...(closes.get(at) ?? []), ...(opens.get(at) ?? [])].join("");
    tagged += doc.sliceString(at, at + 1);
  }
  const ordered = (places: number[]) => places.sort((a, b) => a - b);
  return { tagged, hidden: ordered(hidden), dropped: ordered(dropped) };
}

// The app's types leave out Node's, so import `node:fs` by a name they
// can't see. Tests run in `web/`.
const fs = "node:fs";
const { readFileSync } = await import(/* @vite-ignore */ fs);
/** Emphasis as a person might type it, which the core's tests read too. */
const emphasis = JSON.parse(
  readFileSync("../fixtures/emphasis.json", "utf8"),
) as { cases: { typed: string; spans: string }[] };

const BOLD = "a **bold** b";
const BOLD_SHOWN =
  "a <strong><faint>**</faint>bold<faint>**</faint></strong> b";

describe("live styling", () => {
  it("hides a span's marks away from the cursor", () => {
    expect(drawn(stateOf(BOLD, 0))).toBe("a <strong>bold</strong> b");
    expect(drawn(stateOf(BOLD, 12))).toBe("a <strong>bold</strong> b");
    expect(drawn(stateOf("an *italic* word", 0))).toBe(
      "an <em>italic</em> word",
    );
  });

  it("shows them, faint, while the cursor or the selection touches it", () => {
    // Inside, at either edge, and a selection that reaches it.
    for (const at of [6, 2, 10])
      expect(drawn(stateOf(BOLD, at))).toBe(BOLD_SHOWN);
    expect(drawn(stateOf(BOLD, 0, 3))).toBe(BOLD_SHOWN);
    // Another span's stay hidden.
    expect(drawn(stateOf(`${BOLD} *it*`, 6))).toBe(`${BOLD_SHOWN} <em>it</em>`);
  });

  it("hides them all while the editor has no focus", () => {
    expect(drawn(stateOf(BOLD, 6), false)).toBe("a <strong>bold</strong> b");
  });

  it("shows all the marks of spans nested at one edge at once", () => {
    expect(drawn(stateOf("***both***", 10))).toBe(
      "<em><faint>*</faint><strong><faint>**</faint>both<faint>**</faint></strong><faint>*</faint></em>",
    );
  });

  it("styles underscores as asterisks, but not within a word", () => {
    expect(drawn(stateOf("__b__ and _i_ in snake_case_name", 7))).toBe(
      "<strong>b</strong> and <em>i</em> in snake_case_name",
    );
  });

  it("styles nothing else: code, strikethrough, tags and links stay as typed", () => {
    const plain = "`**code**`, ~~struck~~, <b>tag</b>, [link](x)";
    expect(drawn(stateOf(plain, 0))).toBe(plain);
  });

  it("draws a quote's lines, and never their markers", () => {
    const quote = "> one\n> two\nlazy\n\n> > nested\n> out";
    const shown = "|one\n|two\n|lazy\n\n||nested\n||out";
    // With the cursor at either end of a line, a selection across its start,
    // and no focus.
    for (const at of [2, 5, 8, 11, 22])
      expect(drawn(stateOf(quote, at))).toBe(shown);
    expect(drawn(stateOf(quote, 4, 10))).toBe(shown);
    expect(drawn(stateOf(quote, 8), false)).toBe(shown);
    // A `>` is text until its space.
    expect(drawn(stateOf(">", 1))).toBe(">");
    expect(drawn(stateOf("> ", 2))).toBe("|");
  });

  it("draws a list's items, a bullet for each marker and numbers typed", () => {
    const list = "- one\n  more\n  - in\n- two\n\n7. a\n3. b";
    const shown = "_•one\n_more\n__◦in\n_•two\n\n_<n>7. </n>a\n_<n>3. </n>b";
    for (const at of [2, 5, 8, 14, 30])
      expect(drawn(stateOf(list, at))).toBe(shown);
    expect(drawn(stateOf(list, 2), false)).toBe(shown);
    // A number's indentation and extra spaces don't show.
    expect(drawn(stateOf("  1.   a", 8))).toBe("_<n>1. </n>a");
  });

  it("draws a marker as typed until a space or a move makes it one", () => {
    /** What each key of `typed` at the end of `before` draws on its line. */
    const keys = (before: string, typed: string) =>
      Array.from(typed, (_, i) => {
        const doc = before + typed.slice(0, i + 1);
        return drawn(stateOf(doc, doc.length)).split("\n").at(-1);
      });
    for (const [before, shown] of [
      ["", ""],
      ["a\n\n", ""],
      ["- ", "_•"],
      ["1. ", "_<n>1. </n>"],
      ["> ", "|"],
      ["- a\n- ", "_•"],
    ] as const) {
      for (const typed of ["*it", "**b", "-5", "1.5"])
        expect(keys(before, typed)).toEqual(
          Array.from(typed, (_, i) => shown + typed.slice(0, i + 1)),
        );
    }
    expect(keys("", "- ")).toEqual(["-", "_•"]);
    expect(keys("", "1. ")).toEqual(["1", "1.", "_<n>1. </n>"]);

    // With the cursor anywhere else, or a selection, it is an empty item.
    expect(drawn(stateOf("-\n\n", 3))).toBe("_•\n\n");
    expect(drawn(stateOf("1.\n\n", 1))).toBe("_<n>1.</n>\n\n");
    expect(drawn(stateOf("a\n\n-", 0, 4))).toBe("a\n\n_•");
  });

  it("sets a list in by its longest number, not one still being typed", () => {
    /** The styles of the first two lines of `doc`, the cursor at its end. */
    const lines = (doc: string) => {
      const styles: string[] = [];
      liveStyles(stateOf(doc, doc.length), true).decorations.between(
        0,
        5,
        (from, to, { spec }) => {
          if (from === to) styles.push(spec.attributes.style);
        },
      );
      return styles;
    };
    const list = "1. a\n2. b";
    expect(lines(list)).toHaveLength(2);
    for (const typed of ["1999", "1999.", "1999.5"])
      expect(lines(`${list}\n${typed}`)).toEqual(lines(list));
    expect(lines(`${list}\n1999. c`)[0]).toContain("3 * 1.05ch");
  });

  it("draws quotes and lists in one another", () => {
    expect(drawn(stateOf("> - one\n>   more\n> out\n>\n> two", 9))).toBe(
      "|_•one\n|_more\n|out\n|\n|two",
    );
    expect(drawn(stateOf("1. a\n   > - b", 5))).toBe("_<n>1. </n>a\n|__◦b");
  });

  it("styles bold and italics inside an item, not across two", () => {
    expect(drawn(stateOf("- **a** *b\n  c*\n- *d\n- e*", 0))).toBe(
      "_•<strong>a</strong> <em>b\n_c</em>\n_•*d\n_•e*",
    );
  });

  it("styles bold and italics inside a quote, across its lines", () => {
    expect(drawn(stateOf("> **a** *b\n> c*\n\nd", 18))).toBe(
      "|<strong>a</strong> <em>b\n|c</em>\n\nd",
    );
  });

  it("changes how the text is drawn, never the text", () => {
    const state = stateOf(BOLD, 0);
    expect(drawn(state)).toBe("a <strong>bold</strong> b");
    expect(state.doc.toString()).toBe(BOLD);
  });
});

describe("the editor's emphasis", () => {
  it.each(emphasis.cases)(
    "is what a sent message shows, the core's: %j",
    ({ typed, spans }) => {
      const box = found(stateOf(typed, 0));
      expect(box.tagged).toBe(spans);
      expect(box.hidden).toEqual(box.dropped);
    },
  );
});

describe("a click on hidden marks", () => {
  let view: EditorView | undefined;
  afterEach(() => view?.destroy());

  /** Where a click that lands at `at` puts the cursor. */
  const click = (at: number) => {
    view!.dispatch({
      selection: EditorSelection.cursor(at),
      userEvent: "select.pointer",
    });
    return view!.state.selection.main.head;
  };

  it("puts the cursor in the quote whose line it lands at the start of", () => {
    view = new EditorView({ state: stateOf("> > a\n\n>:(", 0) });
    expect([click(0), click(5), click(7)]).toEqual([4, 5, 7]);
  });

  it("puts the cursor outside them, where it shows", () => {
    // Unfocused, so that every mark is hidden.
    view = new EditorView({ state: stateOf("Make it **bold** then", 0) });

    // Past "bold", by the closing marks, and before it, by the opening.
    expect(click(14)).toBe(16);
    expect(click(10)).toBe(8);
    // Inside the word, away from the marks, where it lands.
    expect(click(12)).toBe(12);
    // A key's move goes where it goes.
    view.dispatch({
      selection: EditorSelection.cursor(14),
      userEvent: "select",
    });
    expect(view.state.selection.main.head).toBe(14);
  });
});

describe("a press in the editor", () => {
  let view: EditorView | undefined;
  afterEach(() => {
    vi.useRealTimers();
    view?.destroy();
    view?.dom.remove();
  });

  /** An editor of `doc` on the page, its cursor at `at`. */
  function show(doc: string, at: number) {
    view = new EditorView({ state: stateOf(doc, at), parent: document.body });
    return view;
  }
  const marksShown = () =>
    view!.contentDOM.querySelectorAll(".cm-md-mark").length;
  const press = (pointerType = "mouse") =>
    view!.contentDOM.dispatchEvent(
      new PointerEvent("pointerdown", {
        button: 0,
        pointerType,
        bubbles: true,
      }),
    );
  const up = () =>
    document.dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
  const key = () =>
    view!.contentDOM.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Shift", bubbles: true }),
    );
  const select = (
    anchor: number,
    head = anchor,
    userEvent = "select.pointer",
  ) => {
    view!.dispatch({
      selection: EditorSelection.single(anchor, head),
      userEvent,
    });
    return view!.state.selection.main.head;
  };

  it("holds the styles till a while after it is up, through a double-click", async () => {
    show(BOLD, 0).focus();
    await vi.waitFor(() => expect(view!.dom.classList).toContain("cm-focused"));
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });

    // A click into the bold word: its marks stay hidden for now.
    press();
    select(6);
    up();
    vi.advanceTimersByTime(HOLD_MS - 1);
    expect(marksShown()).toBe(0);

    // The second click of a double-click lands on the same text, and the
    // marks show only once it has been up a while.
    press();
    select(4, 8);
    up();
    vi.advanceTimersByTime(HOLD_MS - 1);
    expect(marksShown()).toBe(0);
    vi.advanceTimersByTime(1);
    expect(marksShown()).toBe(2);
  });

  it("ends the hold at a key, at once", async () => {
    show(BOLD, 0).focus();
    await vi.waitFor(() => expect(view!.dom.classList).toContain("cm-focused"));
    press();
    select(6);
    expect(marksShown()).toBe(0);
    key();
    expect(marksShown()).toBe(2);
  });

  it("puts a tap's cursor outside hidden marks, but not a key's move", () => {
    // Unfocused, so that every mark is hidden.
    show("Make it **bold** then", 0);
    // A tap's selection, read from the page, is labelled as a key's.
    press("touch");
    expect(select(14, 14, "select")).toBe(16);
    key();
    expect(select(14, 14, "select")).toBe(14);
  });
});
