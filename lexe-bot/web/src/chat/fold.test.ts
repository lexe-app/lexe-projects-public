import { describe, expect, it } from "vitest";
import type { Inline, MdBlock } from "../../wasm/lexe_bot_wasm.js";
import { FOLD_CHARS, FOLD_LINES, fold, foldBlocks } from "./fold";

const lines = (n: number) =>
  Array.from({ length: n }, (_, i) => `line ${i + 1}`).join("\n");

describe("fold", () => {
  it("leaves a short message whole", () => {
    expect(fold("")).toBeNull();
    expect(fold(lines(FOLD_LINES))).toBeNull();
    expect(fold("a".repeat(FOLD_CHARS))).toBeNull();
  });

  it("cuts a message of many lines to its first lines", () => {
    const text = lines(1_000);
    expect(fold(text)).toEqual({ shown: lines(FOLD_LINES), lines: 1_000 });
  });

  it("cuts a long line to its first characters", () => {
    const folded = fold("a".repeat(1_000_000));
    expect(folded).toEqual({ shown: "a".repeat(FOLD_CHARS), lines: 1 });
  });

  it("cuts long lines at the characters first", () => {
    const text = `${"a".repeat(3_000)}\n${"b".repeat(3_000)}\nc`;
    const shown = `${"a".repeat(3_000)}\n${"b".repeat(FOLD_CHARS - 3_001)}`;
    expect(fold(text)).toEqual({ shown, lines: 3 });
  });

  it("never cuts a character in two", () => {
    const text = `a${"😀".repeat(FOLD_CHARS)}`;
    const shown = `a${"😀".repeat(FOLD_CHARS / 2 - 1)}`;
    expect(fold(text)).toEqual({ shown, lines: 1 });
  });
});

describe("foldBlocks", () => {
  const plain = (text: string): Inline => ({ kind: "text", text });
  const line = (...inlines: Inline[]): MdBlock => ({
    kind: "paragraph",
    inlines,
  });
  const quote = (...blocks: MdBlock[]): MdBlock => ({ kind: "quote", blocks });

  it("cuts where the text as typed is cut, its marks counted", () => {
    // As the core parses it.
    const text = "a **bold** b *it*";
    const inlines: Inline[] = [
      plain("a "),
      { kind: "strong", inlines: [plain("bold")] },
      plain(" b "),
      { kind: "emphasis", inlines: [plain("it")] },
    ];
    const cut = (end: number) => foldBlocks([line(...inlines)], text, end);
    expect(cut(2)).toEqual([line(plain("a "))]);
    // Within the opening marks, then the text, then the closing marks.
    expect(cut(3)).toEqual([line(plain("a "))]);
    expect(cut(5)).toEqual([
      line(plain("a "), { kind: "strong", inlines: [plain("b")] }),
    ]);
    expect(cut(9)).toEqual(cut(8));
    expect(cut(8)).toEqual([line(...inlines.slice(0, 2))]);
    expect(cut(12)).toEqual([line(...inlines.slice(0, 2), plain(" b"))]);
    expect(cut(15)).toEqual([
      line(...inlines.slice(0, 3), { kind: "emphasis", inlines: [plain("i")] }),
    ]);
    expect(cut(16)).toEqual([line(...inlines)]);
    expect(cut(17)).toEqual([line(...inlines)]);
  });

  it("cuts quotes where the text is cut, their markers counted", () => {
    const text = "one\n> two\nlazy\n> > *in*\n\nout";
    const blocks = [
      line(plain("one")),
      quote(
        line(plain("two\nlazy")),
        quote(line({ kind: "emphasis", inlines: [plain("in")] })),
      ),
      line(plain("\nout")),
    ];
    const cut = (typed: string) => foldBlocks(blocks, text, typed.length);
    expect(cut("on")).toEqual([line(plain("on"))]);
    expect(cut("one\n> tw")).toEqual([blocks[0], quote(line(plain("tw")))]);
    expect(cut("one\n> two\nla")).toEqual([
      blocks[0],
      quote(line(plain("two\nla"))),
    ]);
    expect(cut("one\n> two\nlazy\n> > *i")).toEqual([
      blocks[0],
      quote(
        line(plain("two\nlazy")),
        quote(line({ kind: "emphasis", inlines: [plain("i")] })),
      ),
    ]);
    expect(cut("one\n> two\nlazy\n> > *in*")).toEqual(blocks.slice(0, 2));
    expect(cut("one\n> two\nlazy\n> > *in*\n\no")).toEqual([
      ...blocks.slice(0, 2),
      line(plain("\no")),
    ]);
    expect(cut(text)).toEqual(blocks);
  });

  it("cuts lists where the text is cut, their markers counted", () => {
    const item = (marker: string | null, ...blocks: MdBlock[]) => ({
      checked: null,
      marker,
      blocks,
    });
    const list = (start: number | null, ...items: ReturnType<typeof item>[]) =>
      ({ kind: "list", start, items }) as const;
    const text = "1. one\n   - two\n     more\n\n2. *six*\nlazy\n\nout";
    const two = item(null, line(plain("two\nmore")));
    const first = item("1.", line(plain("one")), list(null, two), line());
    const six: Inline = { kind: "emphasis", inlines: [plain("six")] };
    const blocks = [
      list(1, first, item("2.", line(six, plain("\nlazy")))),
      line(plain("\nout")),
    ];
    const cut = (typed: string) => foldBlocks(blocks, text, typed.length);

    expect(cut("1. on")).toEqual([list(1, item("1.", line(plain("on"))))]);
    expect(cut("1. one\n   - tw")).toEqual([
      list(
        1,
        item(
          "1.",
          line(plain("one")),
          list(null, item(null, line(plain("tw")))),
        ),
      ),
    ]);
    expect(cut("1. one\n   - two\n     mo")).toEqual([
      list(
        1,
        item(
          "1.",
          line(plain("one")),
          list(null, item(null, line(plain("two\nmo")))),
        ),
      ),
    ]);
    expect(cut("1. one\n   - two\n     more\n\n2. *s")).toEqual([
      list(
        1,
        first,
        item("2.", line({ kind: "emphasis", inlines: [plain("s")] })),
      ),
    ]);
    expect(cut("1. one\n   - two\n     more\n\n2. *six*\nla")).toEqual([
      list(1, first, item("2.", line(six, plain("\nla")))),
    ]);
    expect(cut(text)).toEqual(blocks);
  });

  it("finds a message's lines by any line break", () => {
    const text = "a\r\n> bcd\r\n> e";
    const blocks = [line(plain("a")), quote(line(plain("bcd\r\ne")))];
    const cut = (typed: string) => foldBlocks(blocks, text, typed.length);
    expect(cut("a\r\n> bc")).toEqual([blocks[0], quote(line(plain("bc")))]);
    // Cut before the "\n", as `fold` cuts after a line.
    expect(cut("a\r\n> bcd\r")).toEqual([blocks[0], quote(line(plain("bcd")))]);
  });
});
