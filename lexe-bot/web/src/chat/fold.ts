import type { Inline } from "../../wasm/lexe_bot_wasm.js";

/** Past this many characters, a person's message shows cut. */
export const FOLD_CHARS = 4_000;
/** Past this many lines, a person's message shows cut. */
export const FOLD_LINES = 40;

/** A long message as it shows cut: its start, and its lines in all. */
export type Fold = { shown: string; lines: number };

/**
 * `text` cut to its first `FOLD_LINES` lines within `FOLD_CHARS`
 * characters, if it is longer. Reads only as far as it shows, but for one
 * count of the lines.
 */
export function fold(text: string): Fold | null {
  let end = FOLD_CHARS;
  let at = -1;
  for (let line = 0; line < FOLD_LINES; line++) {
    at = text.indexOf("\n", at + 1);
    if (at === -1 || at >= end) break;
  }
  if (at !== -1 && at < end) end = at;
  if (text.length <= end) return null;

  // Not between a character's two halves.
  if (/[\uD800-\uDBFF]/.test(text[end - 1])) end--;
  let lines = 1;
  for (let i = text.indexOf("\n"); i !== -1; i = text.indexOf("\n", i + 1)) {
    lines++;
  }
  return { shown: text.slice(0, end), lines };
}

/**
 * `inlines`, a person's message as the core shows it, cut where the
 * message's first `end` characters as typed end. The marks of its emphasis
 * count, as typed, though they don't show: one at each end of emphasis, two
 * of strong emphasis.
 */
export function foldInlines(inlines: readonly Inline[], end: number): Inline[] {
  let at = 0;
  const cut = (inlines: readonly Inline[]): Inline[] => {
    const kept: Inline[] = [];
    for (const inline of inlines) {
      if (at >= end) break;
      if (inline.kind === "text") {
        kept.push({ kind: "text", text: inline.text.slice(0, end - at) });
        at += inline.text.length;
      } else if (inline.kind === "emphasis" || inline.kind === "strong") {
        const marks = inline.kind === "strong" ? 2 : 1;
        at += marks;
        const within = cut(inline.inlines);
        if (within.length) kept.push({ kind: inline.kind, inlines: within });
        at += marks;
      }
    }
    return kept;
  };
  return cut(inlines);
}
