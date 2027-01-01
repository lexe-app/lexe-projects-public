/**
 * The CommonMark of the message box, in which its editor finds bold, italics,
 * quotes and lists. lezer's has some quotes and lists start or end on other
 * lines than CommonMark and the core's parser, pulldown-cmark, do. Here they
 * do so on the same ones, so that the box shows what will be sent.
 * `fixtures/quotes.json` and `fixtures/lists.json` have such lines.
 *
 * One rule is a message's own: a line is in an item only by the item's marker
 * or its indentation. CommonMark has one with neither go on with the item's
 * paragraph: see `itemEnd`.
 */

import { commonmarkLanguage } from "@codemirror/lang-markdown";
import { Language } from "@codemirror/language";
import type {
  BlockContext,
  LeafBlock,
  LeafBlockParser,
  Line,
  MarkdownParser,
} from "@lezer/markdown";
import { MAX_DEPTH } from "./containers";

const commonmark = commonmarkLanguage.parser as MarkdownParser;
const { id: QUOTE } = commonmark.nodeSet.types.find(
  (type) => type.name === "Blockquote",
)!;

/**
 * Whether `line`, a quote's so far, may go on with a `>`: one at most three
 * columns in, or after a tab that starts there. lezer takes one any number of
 * columns in, which is code, or a paragraph's text.
 */
function mayContinue(line: Line): boolean {
  let at = line.basePos;
  let column = line.baseIndent;
  while (at < line.pos && column < line.baseIndent + 3) {
    column = line.countIndent(at + 1, at, column);
    at++;
  }
  return at === line.pos;
}

/** A list item's start, which may be all of the item. */
const LIST_ITEM = /^(?:[-+*]|\d{1,9}[.)])(?:[ \t]|$)/;
/** The start of one that may come right after a paragraph's line. */
const LIST_AFTER_TEXT = /^(?:[-+*]|0{0,8}1[.)])[ \t]+[^ \t]/;

/** How many of the open blocks go on with `line`, which lezer keeps to itself. */
function going(line: Line): number {
  return (line as unknown as { depth: number }).depth;
}

/** Whether `line` is outside a quote or an item that is open before it. */
function outside(cx: BlockContext, line: Line): boolean {
  return going(line) < cx.depth;
}

/**
 * Whether `line` is outside an item that is open before it, or a quote around
 * one, as far as `MAX_DEPTH` quotes and items in.
 */
function outsideItem(cx: BlockContext, line: Line): boolean {
  let nested = 0;
  for (let i = 0; i < cx.depth && nested < MAX_DEPTH; i++) {
    const { name } = cx.parentType(i);
    if (name !== "Blockquote" && name !== "ListItem") continue;
    if (name === "ListItem" && i >= going(line)) return true;
    nested++;
  }
  return false;
}

/**
 * Ends a paragraph before a line outside an item it is in, as a blank line
 * there would.
 */
const itemEnd: LeafBlockParser = {
  nextLine(cx, line, leaf) {
    if (!outsideItem(cx, line)) return false;
    (cx as unknown as { finishLeaf(leaf: LeafBlock): void }).finishLeaf(leaf);
    return true;
  },
  finish: () => false,
};

/**
 * Whether a list's item on `line` ends the paragraph above it. One outside
 * what the paragraph is in does. Any other must have text, and the number 1
 * if any. lezer lets the paragraph go on over the first where no list is
 * open, and has the second end it, text and number or not, where one is.
 */
function endsParagraph(cx: BlockContext, line: Line): boolean {
  const item = outside(cx, line) ? LIST_ITEM : LIST_AFTER_TEXT;
  return item.test(line.text.slice(line.pos));
}

/**
 * lezer's parser of a paragraph that starts with a link's definition, such
 * as `[a]: https://a.example`, which takes the definition out. lezer ends a
 * quote there, though a line outside it goes on with its paragraph, as with
 * any other. So then this leaves the definition in.
 */
function linkDefinition(cx: BlockContext, leaf: LeafBlock) {
  const at = internals(commonmark).blockNames.indexOf("LinkReference");
  const own = internals(commonmark).leafBlockParsers[at]?.(cx, leaf);
  if (!own) return null;
  let left = false;
  const parser: LeafBlockParser = {
    nextLine(cx, line, leaf) {
      left ||= outside(cx, line);
      return !left && own.nextLine(cx, line, leaf);
    },
    finish: (cx, leaf) => !left && own.finish(cx, leaf),
  };
  return parser;
}

/** What `parser` has no public way to read or to change. */
function internals(parser: MarkdownParser) {
  return parser as unknown as {
    blockNames: string[];
    leafBlockParsers: (
      | ((cx: BlockContext, leaf: LeafBlock) => LeafBlockParser | null)
      | undefined
    )[];
    /** What ends a paragraph, a kind of block each. */
    endLeafBlock: ((cx: BlockContext, line: Line) => boolean)[];
    /** Whether each kind of block that holds others goes on with a line. */
    skipContextMarkup: Record<
      number,
      (block: unknown, cx: BlockContext, line: Line) => boolean
    >;
  };
}

const parser = commonmark.configure({
  parseBlock: [
    { name: "LinkReference", leaf: linkDefinition },
    { name: "ItemEnd", leaf: () => itemEnd, before: "LinkReference" },
  ],
});

// lezer's own are for bullets and for numbers, after headings, fences and
// quotes.
internals(parser).endLeafBlock = internals(parser).endLeafBlock.toSpliced(
  3,
  2,
  endsParagraph,
);

const continues = internals(parser).skipContextMarkup;
internals(parser).skipContextMarkup = {
  ...continues,
  [QUOTE]: (block, cx, line) =>
    mayContinue(line) && continues[QUOTE]!(block, cx, line),
};

/** The message box's language. */
export const messageLanguage = new Language(
  commonmarkLanguage.data,
  parser,
  [],
  "message",
);
