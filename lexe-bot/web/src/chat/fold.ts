import type { Inline, MdBlock } from "../../wasm/lexe_bot_wasm.js";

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

/** A line break, as the core finds a message's lines. */
const BREAK = /\r\n|\r|\n/;

/**
 * `blocks`, message `text` as the core shows it, cut where `text`'s first
 * `end` characters end. A quote's markers and the marks of emphasis count,
 * as typed, though they don't show.
 */
export function foldBlocks(
  blocks: readonly MdBlock[],
  text: string,
  end: number,
): MdBlock[] {
  // Each line of `blocks` is one of `text`'s, without the markers it starts
  // with. So they are what the last line kept has as typed and lacks here.
  const kept = text.slice(0, end).replace(/\r$/, "").split(BREAK);
  const last = kept.length - 1;
  const typed = text.split(BREAK)[last]!.length;
  const markers = typed - cutBlocks(blocks, last, Infinity).used;
  return cutBlocks(blocks, last, kept[last]!.length - markers).kept;
}

/**
 * `blocks`, a person's message, cut after `room` characters of its line
 * `last`, counted from 0, the marks of its emphasis among them; and how many
 * of that line's characters it `used`, the whole line's if `room` is
 * infinite.
 */
function cutBlocks(blocks: readonly MdBlock[], last: number, room: number) {
  let line = 0;
  let used = 0;
  let done = false;

  /** Counts `n` more characters of the line it is on. */
  const count = (n: number) => {
    if (line < last) return;
    used += n;
    if (used >= room) done = true;
  };
  const nextLine = () => {
    if (line === last) done = true;
    else line++;
  };
  const cutText = (text: string): string => {
    let kept = "";
    for (let rest = text; rest && !done; ) {
      const found = BREAK.exec(rest);
      const part = found ? rest.slice(0, found.index) : rest;
      const left = line === last ? Math.max(room - used, 0) : part.length;
      kept += part.slice(0, left);
      count(part.length);
      if (!found) break;
      rest = rest.slice(found.index + found[0].length);
      if (!done) nextLine();
      if (!done) kept += found[0];
    }
    return kept;
  };
  const cutInlines = (inlines: readonly Inline[]): Inline[] => {
    const kept: Inline[] = [];
    for (const inline of inlines) {
      if (done) break;
      if (inline.kind === "text") {
        const text = cutText(inline.text);
        if (text) kept.push({ kind: "text", text });
      } else if (inline.kind === "emphasis" || inline.kind === "strong") {
        const marks = inline.kind === "strong" ? 2 : 1;
        count(marks);
        const within = cutInlines(inline.inlines);
        if (within.length) kept.push({ kind: inline.kind, inlines: within });
        if (!done) count(marks);
      }
    }
    return kept;
  };
  const cut = (blocks: readonly MdBlock[]): MdBlock[] => {
    const kept: MdBlock[] = [];
    for (const [i, block] of blocks.entries()) {
      // The line break between two blocks.
      if (i > 0 && !done) nextLine();
      if (done) break;
      if (block.kind === "paragraph") {
        kept.push({ kind: "paragraph", inlines: cutInlines(block.inlines) });
      } else if (block.kind === "quote") {
        kept.push({ kind: "quote", blocks: cut(block.blocks) });
      }
    }
    return kept;
  };
  return { kept: cut(blocks), used };
}
