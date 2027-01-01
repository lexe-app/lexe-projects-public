/**
 * The quotes and lists of a message as it is typed, line by line, in a
 * CodeMirror editor of `./messageLanguage`.
 *
 * They are CommonMark's but for three rules. A quote's first `>` is followed by
 * a space: any other is text, as in `>:(`. A line is in an item only by the
 * item's marker or its indentation: see `./messageLanguage`. And at most `MAX_DEPTH` quotes and
 * list items are nested in one another: the rest is text, as is all in a
 * quote that is text. The core finds those of a sent message by the same
 * rules (`core/src/message.rs`), and `fixtures/quotes.json` and
 * `fixtures/lists.json` hold the two to one another.
 */

import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import type { EditorState, Line, Text } from "@codemirror/state";
import type { SyntaxNode, Tree } from "@lezer/common";

/** The most quotes and items nested in one another, as the core's. */
export const MAX_DEPTH = 10;

/** A list, which its items share. */
export interface List {
  /** Its items, in order. */
  items: Item[];
}

/** A list's item. */
export interface Item {
  kind: "item";
  /** Where its first marker is, which no other container shares. */
  from: number;
  list: List;
  /** An ordered item's number and its `.` or `)`, as typed. */
  number: string | null;
  /** How many columns in from what it is in its text is. */
  width: number;
}

/** A quote. */
export interface Quote {
  kind: "quote";
  from: number;
}

export type Container = Quote | Item;

/** A container's marker on a line. */
export interface Marker {
  from: number;
  to: number;
  /** Its part that shows: an ordered item's number, and a space after it. */
  shown: { from: number; to: number } | null;
}

/** A line in a quote or a list. */
export interface ContainedLine {
  /** Where it starts. */
  from: number;
  /** What it is in, outermost first. */
  containers: Container[];
  /**
   * The markers of the first of `containers`, each from where the one before
   * it ends. A quote's is its `>`, any indentation before it and the one
   * space after it. An item's, on its first line, is its `-` or number, any
   * indentation before it and the spaces to its text; on a later line, the
   * indentation that keeps the line in the item. A line that goes on with a
   * quote's paragraph may have fewer than `containers`, or none.
   */
  markers: Marker[];
}

/** Where `line`'s markers end, and its text starts. */
export function markersEnd({ from, markers }: ContainedLine): number {
  return markers.at(-1)?.to ?? from;
}

/** Whether `container` starts on `line`, which is in it. */
export function startsOn(container: Container, line: ContainedLine): boolean {
  return container.from >= line.from;
}

/** How long `item`'s bullet is, or its number with its `.` or `)`. */
export function bulletLength({ number }: Item): number {
  return number?.length ?? 1;
}

/** `line` as one in only the first `count` of its containers, if any. */
export function outermost(
  line: ContainedLine,
  count: number,
): ContainedLine | undefined {
  if (!count) return undefined;
  const containers = line.containers.slice(0, count);
  return { ...line, containers, markers: line.markers.slice(0, count) };
}

/** Whether `text` is blank, as CommonMark has it: a no-break space is not. */
export function isBlank(text: string): boolean {
  return !/[^ \t]/.test(text);
}

/** The lines of each parse that are in quotes and lists, by where they start. */
const found = new WeakMap<Tree, Map<number, ContainedLine>>();

/**
 * `state`'s lines that are in quotes and lists, by where each starts, in
 * order, as far as `tree` is parsed.
 */
export function containedLines(
  state: EditorState,
  tree: Tree = syntaxTree(state),
): ReadonlyMap<number, ContainedLine> {
  let lines = found.get(tree);
  if (!lines) {
    lines = find(state.doc, tree);
    found.set(tree, lines);
  }
  return lines;
}

/** How long a key or a move waits for the text it reads to be parsed. */
const PARSE_MS = 100;

/** The line at `pos` if it is in a quote or a list, its text parsed. */
export function containedLineAt(
  state: EditorState,
  pos: number,
): ContainedLine | undefined {
  const line = state.doc.lineAt(pos);
  const tree = ensureSyntaxTree(state, line.to, PARSE_MS) ?? undefined;
  return containedLines(state, tree).get(line.from);
}

/**
 * All of `state`'s lines that are in quotes and lists, from one parse, for a
 * key at `pos`. Of a text too long to parse in time, those up to `pos`.
 */
export function allContainedLines(
  state: EditorState,
  pos: number,
): ReadonlyMap<number, ContainedLine> {
  const tree =
    ensureSyntaxTree(state, state.doc.length, PARSE_MS) ??
    ensureSyntaxTree(state, state.doc.lineAt(pos).to, PARSE_MS);
  return containedLines(state, tree ?? undefined);
}

/**
 * The innermost item of `line` while its marker may be the start of other
 * text, as the `*` of `*italic*` and the `1.` of `1.5`. It may be while it
 * ends the line, with no space after it, and the cursor is right after it.
 */
export function itemBeingTyped(
  state: EditorState,
  line: ContainedLine | undefined,
): Item | undefined {
  const inner = line?.containers.at(-1);
  const { empty, head } = state.selection.main;
  if (inner?.kind !== "item" || !empty) return undefined;
  const end = inner.from + bulletLength(inner);
  return head === end && end === state.doc.lineAt(end).to ? inner : undefined;
}

/** `line` as it is drawn and as the keys take it: without `itemBeingTyped`. */
export function asTyped(
  state: EditorState,
  line: ContainedLine | undefined,
): ContainedLine | undefined {
  return line && itemBeingTyped(state, line)
    ? outermost(line, line.containers.length - 1)
    : line;
}

/** A line, and how far its markers so far reach. */
interface Reading {
  line: Line;
  contained: ContainedLine;
  /** Where the last of them ends, in the line. */
  at: number;
  /** The column there. */
  column: number;
  /**
   * The column that the indentation of what follows counts from, which is
   * past `column` where a tab is in part a marker's space.
   */
  base: number;
}

/** The lines of `doc`, parsed as `tree`, that are in quotes and lists. */
function find(doc: Text, tree: Tree): Map<number, ContainedLine> {
  const readings = new Map<number, Reading>();
  const reading = (n: number): Reading => {
    let read = readings.get(n);
    if (!read) {
      const line = doc.line(n);
      const contained = { from: line.from, containers: [], markers: [] };
      read = { line, contained, at: 0, column: 0, base: 0 };
      readings.set(n, read);
    }
    return read;
  };

  /** Puts `container` on lines `first` to `last`, after those it is in. */
  const put = (container: Container, first: number, last: number) => {
    for (let n = first; n <= last; n++) {
      const read = reading(n);
      const { contained, line } = read;
      const from = line.from + read.at;
      // A line that lacks a container's marker lacks those inside it too.
      const whole = contained.markers.length === contained.containers.length;
      if (whole && readMarker(read, container, n === first)) {
        const to = line.from + read.at;
        contained.markers.push({ from, to, shown: null });
        if (n === first && container.kind === "item" && container.number) {
          const end = container.from + bulletLength(container);
          const spaced = doc.sliceString(end, end + 1) === " " ? 1 : 0;
          const shown = { from: container.from, to: end + spaced };
          contained.markers.at(-1)!.shown = shown;
        }
      }
      contained.containers.push(container);
    }
  };

  const walk = (parent: SyntaxNode, depth: number) => {
    for (let node = parent.firstChild; node; node = node.nextSibling) {
      if (node.name === "Blockquote") {
        if (depth === MAX_DEPTH) continue;
        if (doc.sliceString(node.from, node.from + 2) !== "> ") continue;
        const first = doc.lineAt(node.from).number;
        put(
          { kind: "quote", from: node.from },
          first,
          doc.lineAt(node.to).number,
        );
        walk(node, depth + 1);
      } else if (node.name === "BulletList" || node.name === "OrderedList") {
        if (depth === MAX_DEPTH) continue;
        const list: List = { items: [] };
        const nodes = node.getChildren("ListItem");
        for (const [i, item] of nodes.entries()) {
          const mark = item.firstChild!;
          const first = doc.lineAt(mark.from).number;
          const next = nodes[i + 1]?.firstChild;
          // Blank lines between two items are in the first of them, and
          // those after the list's text are in none of it.
          let last = next
            ? doc.lineAt(next.from).number - 1
            : doc.lineAt(item.to).number;
          while (!next && last > first) {
            const { line, at } = reading(last);
            if (!isBlank(line.text.slice(at))) break;
            last--;
          }
          const typed = doc.sliceString(mark.from, mark.to);
          const container: Item = {
            kind: "item",
            from: mark.from,
            list,
            number: node.name === "OrderedList" ? typed : null,
            width: 0,
          };
          list.items.push(container);
          put(container, first, Math.max(first, last));
          walk(item, depth + 1);
        }
      }
    }
  };
  walk(tree.topNode, 0);

  const inOrder = [...readings].sort(([a], [b]) => a - b);
  const lines = inOrder.map(([, { contained }]) => contained);
  return new Map(
    lines
      .filter(({ containers }) => containers.length)
      .map((line) => [line.from, line]),
  );
}

/**
 * Reads the marker of `container` that is next on the line of `read`, its
 * own if that is the `first` of its lines: whether it is there.
 */
function readMarker(
  read: Reading,
  container: Container,
  first: boolean,
): boolean {
  const { text } = read.line;
  let { at, column, base } = read;

  /** Reads spaces and tabs while before column `until`. */
  const space = (until: number) => {
    while (column < until && (text[at] === " " || text[at] === "\t")) {
      column += text[at] === " " ? 1 : 4 - (column % 4);
      at++;
    }
  };
  /**
   * Reads the one space after a marker. A tab's other columns count as what
   * follows, so it is left.
   */
  const oneSpace = () => {
    const next = text[at];
    if (next === " ") {
      at++;
      column++;
    }
    base = column + (next === "\t" ? 1 : 0);
  };

  if (container.kind === "quote") {
    // At most three columns in, or after a tab that starts there.
    space(base + 3);
    if (text[at] !== ">") return false;
    at++;
    column++;
    oneSpace();
  } else if (first) {
    const from = base;
    space(Infinity);
    const length = bulletLength(container);
    at += length;
    column += length;
    const end = { at, column };
    space(Infinity);
    // Past four spaces after it, or with nothing after it, only the first
    // is the marker's.
    if (at === text.length || column > end.column + 4) {
      ({ at, column } = end);
      oneSpace();
      base = Math.max(base, end.column + 1);
    } else {
      base = column;
    }
    container.width = base - from;
  } else {
    base += container.width;
    space(base);
    if (column < base) return false;
  }
  Object.assign(read, { at, column, base });
  return true;
}

/** The parts of `line`'s markers that don't show, in order. */
export function hiddenMarkers({ markers }: ContainedLine) {
  const parts = markers.flatMap(({ from, to, shown }) =>
    shown
      ? [
          { from, to: shown.from },
          { from: shown.to, to },
        ]
      : [{ from, to }],
  );
  const hidden: { from: number; to: number }[] = [];
  for (const { from, to } of parts) {
    if (from === to) continue;
    const last = hidden.at(-1);
    if (last?.to === from) last.to = to;
    else hidden.push({ from, to });
  }
  return hidden;
}
