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
