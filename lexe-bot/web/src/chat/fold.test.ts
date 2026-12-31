import { describe, expect, it } from "vitest";
import type { Inline } from "../../wasm/lexe_bot_wasm.js";
import { FOLD_CHARS, FOLD_LINES, fold, foldInlines } from "./fold";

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

describe("foldInlines", () => {
  const plain = (text: string): Inline => ({ kind: "text", text });
  // "a **bold** b *it*", as the core parses it.
  const inlines: Inline[] = [
    plain("a "),
    { kind: "strong", inlines: [plain("bold")] },
    plain(" b "),
    { kind: "emphasis", inlines: [plain("it")] },
  ];
  const cut = (end: number) => foldInlines(inlines, end);

  it("cuts where the text as typed is cut, its marks counted", () => {
    expect(cut(0)).toEqual([]);
    expect(cut(2)).toEqual([plain("a ")]);
    // Within the opening marks, then the text, then the closing marks.
    expect(cut(3)).toEqual([plain("a ")]);
    expect(cut(5)).toEqual([
      plain("a "),
      { kind: "strong", inlines: [plain("b")] },
    ]);
    expect(cut(9)).toEqual(cut(8));
    expect(cut(8)).toEqual(inlines.slice(0, 2));
    expect(cut(12)).toEqual([...inlines.slice(0, 2), plain(" b")]);
    expect(cut(15)).toEqual([
      ...inlines.slice(0, 3),
      { kind: "emphasis", inlines: [plain("i")] },
    ]);
    expect(cut(16)).toEqual(inlines);
    expect(cut(17)).toEqual(inlines);
  });
});
