/**
 * The CommonMark of the message box, in which its editor finds bold, italics
 * and quotes. lezer's goes on with a quote over some lines on which the
 * core's parser, pulldown-cmark, ends it. Here it ends on them too, so that
 * the box shows what will be sent. `fixtures/quotes.json` has such lines.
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

/** Whether `line` has fewer `>` than the quotes that are open before it. */
function outside(cx: BlockContext, line: Line): boolean {
  let quotes = 0;
  for (let depth = 0; depth < cx.depth; depth++) {
    if (cx.parentType(depth).id === QUOTE) quotes++;
  }
  return line.markers.length < quotes;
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
    {
      name: "ListAfterQuote",
      // A list outside a quote ends the quote's paragraph. lezer has the
      // paragraph go on over an empty item, and over a list numbered from
      // other than 1, which can't interrupt one that they stand beside.
      endLeaf: (cx, line) =>
        outside(cx, line) && LIST_ITEM.test(line.text.slice(line.pos)),
    },
  ],
});

const goesOn = internals(parser).skipContextMarkup;
internals(parser).skipContextMarkup = {
  ...goesOn,
  [QUOTE]: (block, cx, line) =>
    mayContinue(line) && goesOn[QUOTE]!(block, cx, line),
};

/** The message box's language. */
export const messageLanguage = new Language(
  commonmarkLanguage.data,
  parser,
  [],
  "message",
);
