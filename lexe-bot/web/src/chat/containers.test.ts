import { ensureSyntaxTree } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { type Container, containedLines, hiddenMarkers } from "./containers";
import { messageLanguage } from "./messageLanguage";

/** An editor of `doc`, and its lines in quotes and lists, from a whole parse. */
function parsed(doc: string) {
  const state = EditorState.create({ doc, extensions: [messageLanguage] });
  const tree = ensureSyntaxTree(state, doc.length, 5_000)!;
  return { state, lines: containedLines(state, tree) };
}

/** What each of `doc`'s lines is in, outermost first: `>`, `-` or `1.`. */
function containers(doc: string): string[] {
  const { state, lines } = parsed(doc);
  return Array.from({ length: state.doc.lines }, (_, i) => {
    const line = lines.get(state.doc.line(i + 1).from);
    const shown = line?.containers.map((container) =>
      container.kind === "quote" ? ">" : (container.number ?? "-"),
    );
    return shown?.join(" ") ?? "";
  });
}

// The app's types leave out Node's, so import `node:fs` by a name they
// can't see. Tests run in `web/`.
const fs = "node:fs";
const { readFileSync } = await import(/* @vite-ignore */ fs);
const fixture = (name: string) =>
  JSON.parse(readFileSync(`../fixtures/${name}.json`, "utf8")).cases;
/** Quotes and lists as a person might type them, which the core's read too. */
const quotes: { typed: string; quotes: string }[] = fixture("quotes");
const lists: { typed: string; lists: string }[] = fixture("lists");

/**
 * `doc` with each of its lists in `<ul>` or `<ol>`, each item in `<li>`, each
 * quote in `<q>`, and each line's markers in `<m>`.
 */
function tagged(doc: string): string {
  const { state, lines } = parsed(doc);
  const list = (of: Container | undefined) =>
    of?.kind === "item" ? of.list : undefined;
  const wrap = (of: Container) =>
    of.kind === "quote" ? "" : of.number ? "ol" : "ul";
  let tags = "";
  let open: Container[] = [];
  for (let n = 1; n <= state.doc.lines + 1; n++) {
    const line = n <= state.doc.lines ? state.doc.line(n) : null;
    const found = line && lines.get(line.from);
    const next = found?.containers ?? [];
    let same = 0;
    while (same < open.length && open[same] === next[same]) same++;
    // The next item of a list that is open starts no list, and ends none.
    const goesOn = (i: number) =>
      i === same && !!list(open[i]) && list(open[i]) === list(next[i]);

    for (let i = open.length - 1; i >= same; i--) {
      tags += open[i]!.kind === "quote" ? "</q>" : "</li>";
      if (wrap(open[i]!) && !goesOn(i)) tags += `</${wrap(open[i]!)}>`;
    }
    if (!line) break;
    if (n > 1) tags += "\n";
    for (let i = same; i < next.length; i++) {
      if (wrap(next[i]!) && !goesOn(i)) tags += `<${wrap(next[i]!)}>`;
      tags += next[i]!.kind === "quote" ? "<q>" : "<li>";
    }
    const end = found?.markers.at(-1)?.to ?? line.from;
    if (end > line.from) tags += `<m>${state.sliceDoc(line.from, end)}</m>`;
    tags += state.sliceDoc(end, line.to);
    open = next;
  }
  return tags;
}

// The editor has only "\n" for a line break.
const unix = (text: string) => text.replace(/\r\n/g, "\n");

describe("the box's quotes and lists", () => {
  it.each(quotes)("has the shared quotes: %j", (shared) => {
    expect(tagged(shared.typed)).toBe(unix(shared.quotes));
  });

  it.each(lists)("has the shared lists: %j", (shared) => {
    expect(tagged(shared.typed)).toBe(unix(shared.lists));
  });
});

describe("a quote", () => {
  it("starts with a `>` and a space, unlike any other `>`", () => {
    expect(containers("> a")).toEqual([">"]);
    expect(containers("> ")).toEqual([">"]);
    for (const typed of [">a", ">5 items", ">:(", ">", ">\ta"])
      expect(containers(typed)).toEqual([""]);
  });

  it("takes in later lines as CommonMark does", () => {
    // With no space, with no marker, and one past a blank line.
    expect(containers("> a\n>b\nc\n\nd")).toEqual([">", ">", ">", "", ""]);
    expect(containers("a\n> b\n>\n> c")).toEqual(["", ">", ">", ">"]);
  });

  it("ends where a list, a heading or code starts, as the core ends it", () => {
    for (const next of ["- b", "- ", "2. b", "# b", "```"])
      expect(containers(`> a\n${next}`)[1]).not.toContain(">");
    // Four columns in, a `>` is text: here, in the quote's paragraph.
    const markers = (typed: string) =>
      parsed(typed)
        .lines.get(4)
        ?.markers.map(({ to }) => to);
    expect(markers("> a\n   > b")).toEqual([9]);
    expect(markers("> a\n    > b")).toEqual([]);
    expect(containers("> \n    > b")).toEqual([">", ""]);
    // A link's definition is a paragraph like any other.
    expect(containers("> [a]: https://a.example\nb")).toEqual([">", ">"]);
  });
});

describe("a list", () => {
  it("starts with a bullet or a number, and a space or nothing", () => {
    for (const typed of ["- a", "* a", "+ a", "-", "- "])
      expect(containers(typed)).toEqual(["-"]);
    expect(containers("7) a")).toEqual(["7)"]);
    for (const typed of ["-a", "1.a", "1 .", "---", "- - -", "1234567890. a"])
      expect(containers(typed)).toEqual([""]);
  });

  it("starts under text only with text of its own, and from 1", () => {
    expect(containers("a\n- b")).toEqual(["", "-"]);
    expect(containers("a\n1. b")).toEqual(["", "1."]);
    expect(containers("a\n01. b")).toEqual(["", "01."]);
    for (const next of ["-", "- ", "1. ", "2. b"]) {
      expect(containers(`a\n${next}`)).toEqual(["", ""]);
      // In an item too.
      expect(containers(`1. a\n   ${next}`)).toEqual(["1.", "1."]);
    }
  });

  it("ends at a line that isn't indented to its text", () => {
    expect(containers("- a\nb")).toEqual(["-", ""]);
    expect(containers("- a\n  b\nc")).toEqual(["-", "-", ""]);
    expect(containers("- a\n  - b\n  c")).toEqual(["-", "- -", "-"]);
    // What follows is under that line's text.
    expect(containers("1. a\nb\n2. c")).toEqual(["1.", "", ""]);
    // A quote around it goes on by its own `>`, and is left without.
    expect(containers("> - a\n> b")).toEqual(["> -", ">"]);
    expect(containers("> - a\nb")).toEqual(["> -", ""]);
    // A quote in it goes on with no `>`, as any quote does.
    expect(containers("- > a\n  b\nc")).toEqual(["- >", "- >", ""]);
    // Too far in to start anything, and not far enough for the item.
    expect(containers("1234. a\n     b\n     - c")).toEqual(["1234.", "", ""]);
  });

  it("has its items share it", () => {
    const { lines } = parsed("9. a\n10. b\n\n- c\n* d");
    const found = [...lines.values()].flatMap((line) => line.containers);
    const of = (at: number) => {
      const item = found[at]!;
      return item.kind === "item" ? item.list : undefined;
    };
    expect(of(0)).toBe(of(1));
    expect(of(3)).not.toBe(of(2));
  });
});

describe("quotes and lists in one another", () => {
  it("nest ten deep together, and no deeper", () => {
    expect(containers(`${"> ".repeat(10)}a`)).toEqual([
      Array(10).fill(">").join(" "),
    ]);
    const { lines } = parsed(`${"> - ".repeat(5)}> a`);
    const line = lines.get(0)!;
    expect([line.containers.length, line.markers.length]).toEqual([10, 10]);
    expect(containers("> - > a")).toEqual(["> - >"]);
  });
});

describe("a line's markers", () => {
  /** What is left of `doc`'s first line without its hidden markers. */
  const shown = (doc: string) => {
    const { state, lines } = parsed(doc);
    let text = state.doc.line(1).text;
    for (const { from, to } of hiddenMarkers(lines.get(0)!).reverse())
      text = text.slice(0, from) + text.slice(to);
    return text;
  };

  it("show an ordered item's number alone, with one space", () => {
    expect(shown("> - a")).toBe("a");
    expect(shown("> 1.   a")).toBe("1. a");
    expect(shown("  12) a")).toBe("12) a");
    expect(shown("1.")).toBe("1.");
    expect(shown("- 1. - a")).toBe("1. a");
  });
});
