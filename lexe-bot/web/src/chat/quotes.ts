/**
 * The quotes of a message as it is typed, in a CodeMirror editor of
 * `./messageLanguage`, and the selection and the keys around them.
 *
 * A quote is a CommonMark block quote whose first line's `>` is followed by
 * a space, at the top of the text or straight inside another quote, at most
 * `MAX_DEPTH` deep. Any other `>` is text, as in `>:(`. The core finds the
 * quotes of a sent message by the same rule, and `fixtures/quotes.json`
 * holds the two to one another.
 *
 * A quote's markers never show (see `./liveStyling`), so the cursor must not
 * stand before or among them, where typing would be outside the quote though
 * it looks inside. `outsideMarkers`, a transaction filter, holds it out: it
 * moves each end of the selection that would stand there to just after them,
 * whatever put it there. The filter can't tell Left from Home, nor what a
 * deletion was to take, so `quoteKeymap` has the few commands that need it
 * look for markers first.
 */

import {
  cursorCharLeft,
  cursorGroupLeft,
  deleteCharBackward,
  deleteCharForward,
  deleteGroupBackward,
  deleteGroupForward,
  deleteLineBoundaryBackward,
  deleteLineBoundaryForward,
  deleteToLineEnd,
  selectCharLeft,
  selectGroupLeft,
} from "@codemirror/commands";
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import {
  EditorSelection,
  EditorState,
  type StateCommand,
} from "@codemirror/state";
import type { Command, KeyBinding } from "@codemirror/view";
import type { SyntaxNode, Tree } from "@lezer/common";

/** The most quotes nested in one another, as the core's. */
const MAX_DEPTH = 10;

/** A line in a quote. */
export interface QuotedLine {
  /** Where it starts. */
  from: number;
  /** How many quotes it is in. */
  depth: number;
  /**
   * Where each of its markers ends, outermost first, a marker being its `>`,
   * any indentation before it and the one space after it. A line that
   * continues a paragraph may have fewer than `depth`, or none.
   */
  marks: number[];
}

/** `state`'s lines between `from` and `to` that are in quotes, in order. */
export function quotedLines(
  state: EditorState,
  { from, to } = { from: 0, to: state.doc.length },
  tree: Tree = syntaxTree(state),
): QuotedLine[] {
  const { doc } = state;
  const lines = new Map<number, QuotedLine>();
  const last = doc.lineAt(to).number;
  tree.iterate({
    from: doc.lineAt(from).from,
    to: doc.lineAt(to).to,
    enter: ({ name, node, from: start, to: end }) => {
      if (name === "Blockquote") {
        const depth = depthOf(state, node);
        if (!depth) return;
        const first = Math.max(
          doc.lineAt(start).number,
          doc.lineAt(from).number,
        );
        for (let n = first; n <= Math.min(doc.lineAt(end).number, last); n++) {
          const line = lines.get(n);
          if (line) line.depth = depth;
          else lines.set(n, { from: doc.line(n).from, depth, marks: [] });
        }
      } else if (name === "QuoteMark") {
        // A line's outer markers come first; any past its depth are text.
        const line = lines.get(doc.lineAt(start).number);
        if (!line || line.marks.length === line.depth) return;
        const spaced = doc.sliceString(end, end + 1) === " ";
        line.marks.push(spaced ? end + 1 : end);
      }
    },
  });
  return [...lines].sort(([a], [b]) => a - b).map(([, line]) => line);
}

/** How deep in quotes `node`, a block quote, is, itself counted; 0 if it is text. */
function depthOf(state: EditorState, node: SyntaxNode): number {
  let depth = 0;
  for (let at: SyntaxNode | null = node; at?.parent; at = at.parent) {
    const start = state.doc.sliceString(at.from, at.from + 2);
    if (at.name !== "Blockquote" || start !== "> ") return 0;
    depth++;
  }
  return depth > MAX_DEPTH ? 0 : depth;
}

/**
 * Breaks a quote's line, and starts the new one with the same markers. On a
 * line that holds only its markers it ends the innermost quote instead: the
 * line loses that quote's marker, and so is blank within any outer ones,
 * which is what ends a quote in CommonMark, and the cursor goes to a line
 * like it below.
 */
export const breakQuoteLine: StateCommand = ({ state, dispatch }) => {
  const { from, to, empty } = state.selection.main;
  const markers = markersAt(state, from);
  if (!markers || from < markers.end) return false;

  const line = state.doc.lineAt(from);
  const blank = !state.doc.sliceString(markers.end, line.to).trim();
  const ends = empty && blank;
  const kept = ends ? markers.innermost : markers.end;
  const start = state.doc.sliceString(line.from, kept);
  const changes = ends
    ? { from: kept, to: line.to, insert: state.lineBreak + start }
    : { from, to, insert: state.lineBreak + start };
  dispatch(
    state.update({
      changes,
      selection: { anchor: changes.from + 1 + start.length },
      scrollIntoView: true,
      userEvent: "input",
    }),
  );
  return true;
};

/**
 * Deletes the innermost marker of a quote's line, from just after it, which
 * takes the line out of that quote. A line that goes on with the paragraph
 * of the line above would stay in the quote without its marker, and nothing
 * would be seen to change: it is joined to the line above instead.
 */
export const deleteQuoteMarker: StateCommand = ({ state, dispatch }) => {
  const { head, empty } = state.selection.main;
  const markers = markersAt(state, head);
  if (!empty || head !== markers?.end) return false;

  const marker = { from: markers.innermost, to: markers.end };
  const without = state.update({ changes: marker }).state;
  const stays = quotedLineAt(without, marker.from)?.depth === markers.depth;
  const { from } = state.doc.lineAt(head);
  dispatch(
    state.update({
      changes: stays && from > 0 ? { from: from - 1, to: markers.end } : marker,
      scrollIntoView: true,
      userEvent: "delete.backward",
    }),
  );
  return true;
};

/**
 * Deletes forward from the end of a line to the text of the next one, where
 * that has markers, so that they aren't left in the middle of a line.
 */
export const joinQuoteLine: StateCommand = ({ state, dispatch }) => {
  const { head, empty } = state.selection.main;
  if (!empty || head !== state.doc.lineAt(head).to) return false;
  if (head === state.doc.length) return false;
  const markers = markersAt(state, head + 1);
  if (!markers) return false;

  dispatch(
    state.update({
      changes: { from: head, to: markers.end },
      scrollIntoView: true,
      userEvent: "delete.forward",
    }),
  );
  return true;
};

/**
 * Moves the cursor, or the selection's head if it `extends` it, from the
 * start of a quoted line's text to the end of the line above, if any.
 */
const toLineAbove =
  ({ extends: extended }: { extends: boolean }): Command =>
  (view) => {
    const { state } = view;
    const { main } = state.selection;
    if (!main.empty && !extended) return false;
    const markers = markersAt(state, main.head);
    if (!markers || view.moveByChar(main, false).head >= markers.end) {
      return false;
    }

    const { from } = state.doc.lineAt(main.head);
    if (from === 0) return true;
    const anchor = extended ? main.anchor : from - 1;
    view.dispatch({
      selection: { anchor, head: from - 1 },
      scrollIntoView: true,
      userEvent: "select",
    });
    return true;
  };

/** What each of an editor's commands tries first, for a quote's markers. */
const TRIED_FIRST = new Map<Command, Command>([
  [cursorCharLeft, toLineAbove({ extends: false })],
  [cursorGroupLeft, toLineAbove({ extends: false })],
  [selectCharLeft, toLineAbove({ extends: true })],
  [selectGroupLeft, toLineAbove({ extends: true })],
  [deleteCharBackward, deleteQuoteMarker],
  [deleteGroupBackward, deleteQuoteMarker],
  [deleteLineBoundaryBackward, deleteQuoteMarker],
  [deleteCharForward, joinQuoteLine],
  [deleteGroupForward, joinQuoteLine],
  [deleteLineBoundaryForward, joinQuoteLine],
  [deleteToLineEnd, joinQuoteLine],
]);

/** `bindings`, whose commands take a quote's markers as one with its bar. */
export function quoteKeymap(bindings: readonly KeyBinding[]): KeyBinding[] {
  const wrapped = (command?: Command): Command | undefined => {
    const first = command && TRIED_FIRST.get(command);
    return first ? (view) => first(view) || command(view) : command;
  };
  return bindings.map((binding) => ({
    ...binding,
    run: wrapped(binding.run),
    shift: wrapped(binding.shift),
  }));
}

/**
 * Keeps both ends of the selection out of quotes' markers: see the module's
 * docs. Only a selection of all the text, made at once, starts before them.
 */
export const outsideMarkers = EditorState.transactionFilter.of((tr) => {
  if (!tr.selection && !tr.docChanged) return tr;
  const { state } = tr;
  const { main } = state.selection;
  const all = main.anchor === 0 && main.head === state.doc.length;
  if (all && !main.empty && !tr.isUserEvent("select.pointer")) return tr;

  const after = (pos: number) =>
    Math.max(pos, markersAt(state, pos)?.end ?? pos);
  const anchor = after(main.anchor);
  const head = after(main.head);
  if (anchor === main.anchor && head === main.head) return tr;
  // With the column that Up and Down keep to.
  const moved = EditorSelection.range(anchor, head, main.goalColumn);
  return [tr, { selection: EditorSelection.create([moved]), sequential: true }];
});

/** How long a key or a move waits for the text up to it to be parsed. */
const PARSE_MS = 100;

/** The line at `pos` if it is in a quote, from a parse of the text up to it. */
function quotedLineAt(state: EditorState, pos: number): QuotedLine | undefined {
  const line = state.doc.lineAt(pos);
  const tree = ensureSyntaxTree(state, line.to, PARSE_MS) ?? undefined;
  return quotedLines(state, line, tree)[0];
}

/**
 * Where the innermost quote marker of the line at `pos` starts, where it and
 * so the line's markers end, and how many quotes the line is in; null if the
 * line has no marker.
 */
function markersAt(state: EditorState, pos: number) {
  const line = quotedLineAt(state, pos);
  const end = line?.marks.at(-1);
  if (!line || end === undefined) return null;
  return { innermost: line.marks.at(-2) ?? line.from, end, depth: line.depth };
}
