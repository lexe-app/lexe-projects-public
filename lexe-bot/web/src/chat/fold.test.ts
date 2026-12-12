import { describe, expect, it } from "vitest";
import { FOLD_CHARS, FOLD_LINES, fold } from "./fold";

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
