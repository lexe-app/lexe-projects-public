/**
 * The selection and the keys around the markers of quotes and lists, in a
 * message as it is typed: see `./containers`.
 *
 * A quote's `>`, an item's bullet and the indentation that keeps a line in an
 * item never show (see `./liveStyling`), so the cursor must not stand before
 * or among them, where typing would be outside the quote or the item though
 * it looks inside. `outsideMarkers`, a transaction filter, holds it out: it
 * moves each end of the selection that would stand there to just after them,
 * whatever put it there. The filter can't tell Left from Home, nor what a
 * deletion was to take, so `markerKeymap` has the few commands that need it
 * look for markers first. An ordered item's number shows, and is text.
 *
 * A deletion back from within a line's text, of a word or to the line's start,
 * stops at its markers: `deletedToText`, a filter too.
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
import {
  type ChangeSpec,
  EditorSelection,
  EditorState,
  type StateCommand,
  type Text,
} from "@codemirror/state";
import type { Command, KeyBinding } from "@codemirror/view";
import {
  allContainedLines,
  asTyped,
  type ContainedLine,
  type Container,
  containedLineAt,
  hiddenMarkers,
  type Item,
  isBlank,
  markersEnd,
  outermost,
  startsOn,
} from "./containers";

/** The highest number that an ordered item may have. */
const MAX_NUMBER = 999_999_999;

/**
 * Breaks a line in a quote or an item. In a quote, the new line starts with
 * the same markers. In an item, it starts the next item, and the items after
 * it that counted up from it are raised by one. A marker still being typed is
 * text here: see `asTyped`. So is a number from where the cursor is before or
 * inside it, and the line is broken as one in only what the number is in.
 *
 * On a line that holds only its markers it ends the innermost quote or item
 * instead. The line loses that marker, and so is blank within any outer ones,
 * which ends a quote and lets what is typed next be outside a list, and the
 * cursor goes to a line like it below. An item in another moves out to be
 * the next item there.
 */
export const breakContainedLine: StateCommand = ({ state, dispatch }) => {
  const { doc, selection } = state;
  const { from, to, empty } = selection.main;
  if (!containedLineAt(state, from)) return false;
  const lines = allContainedLines(state, from);
  const whole = asTyped(state, lines.get(doc.lineAt(from).from));
  const cut = whole?.markers.findIndex(({ to }) => from < to) ?? -1;
  const line = whole && cut >= 0 ? outermost(whole, cut) : whole;
  if (!line) return false;
  const { containers, markers } = line;
  const end = markersEnd(line);
  const inner = containers.at(-1)!;
  if (inner.kind === "quote" && !markers.length) return false;

  /** Dispatches `changes`, the first of which inserts `insert` at `at`. */
  const change = (at: number, insert: string, changes: ChangeSpec[]) => {
    dispatch(
      state.update({
        changes,
        selection: { anchor: at + insert.length },
        scrollIntoView: true,
        userEvent: "input",
      }),
    );
    return true;
  };

  const marker = markers[containers.length - 1];
  const lineEnd = doc.lineAt(from).to;
  const blank = isBlank(doc.sliceString(end, lineEnd));
  if (empty && blank && marker && holdsNothing(doc, lines, line)) {
    const outer = containers.at(-2);
    if (inner.kind === "item" && outer?.kind === "item") {
      // In an item that starts on this line too, the line is that one's.
      const own = markers.at(-2)!;
      const starts = startsOn(outer, line);
      const at = starts ? marker.from : own.from;
      const insert = starts ? "" : nextMarker(doc, lines, outer);
      const raised = starts ? [] : raise(doc, lines, outer, lineEnd);
      return change(at, insert, [{ from: at, to: lineEnd, insert }, ...raised]);
    }
    const start = goesOn(doc, line, markers.length - 1);
    const insert = state.lineBreak + start;
    const { from: at } = marker;
    return change(at, insert, [{ from: at, to: lineEnd, insert }]);
  }

  if (inner.kind === "quote") {
    const insert = state.lineBreak + goesOn(doc, line, markers.length);
    return change(from, insert, [{ from, to, insert }]);
  }
  const start = goesOn(doc, line, containers.length - 1);
  const insert = state.lineBreak + start + nextMarker(doc, lines, inner);
  return change(from, insert, [
    { from, to, insert },
    ...raise(doc, lines, inner, to),
  ]);
};

/** A text's lines in quotes and lists, all of one parse. */
type Lines = ReadonlyMap<number, ContainedLine>;

/**
 * Whether the innermost quote or item of `line`, which is blank but for its
 * markers, ends with it: any quote, and an item that holds nothing.
 */
function holdsNothing(doc: Text, lines: Lines, line: ContainedLine): boolean {
  const inner = line.containers.at(-1)!;
  if (inner.kind === "quote") return true;
  if (!startsOn(inner, line)) return false;
  for (let at = doc.lineAt(line.from).to; at < doc.length; ) {
    const next = doc.lineAt(at + 1);
    const contained = lines.get(next.from);
    if (!contained?.containers.includes(inner)) break;
    if (!isBlank(doc.sliceString(markersEnd(contained), next.to))) return false;
    at = next.to;
  }
  return true;
}

/** What starts a line below `line` that is in the first `count` it is in. */
function goesOn(doc: Text, line: ContainedLine, count: number): string {
  const starts = line.containers.slice(0, count).map((container, i) => {
    const marker = line.markers[i];
    const first = startsOn(container, line);
    if (container.kind === "item" && (first || !marker)) {
      return " ".repeat(container.width);
    }
    return marker ? doc.sliceString(marker.from, marker.to) : "> ";
  });
  return starts.join("");
}

/**
 * The number `by` after `number`, an item's with its `.` or `)`, as long as
 * that is if it starts with a zero.
 */
function nextNumber(number: string, by = 1): string {
  const digits = number.slice(0, -1);
  const next = Math.min(Number(digits) + by, MAX_NUMBER);
  const length = digits.startsWith("0") ? digits.length : 0;
  return String(next).padStart(length, "0") + number.at(-1);
}

/** The marker of the item after `item`, as its own is typed. */
function nextMarker(doc: Text, lines: Lines, item: Item): string {
  const line = lines.get(doc.lineAt(item.from).from)!;
  const { from, to } = line.markers[line.containers.indexOf(item)]!;
  const typed = doc.sliceString(from, to);
  const spaced = /\s$/.test(typed) ? typed : `${typed} `;
  const { number } = item;
  return number ? spaced.replace(number, nextNumber(number)) : spaced;
}

/**
 * The changes after `to` that make room for a new item after `item`: each
 * item that counted up from it is raised to count up from the new one. Where
 * a number gains a digit, the lines under it move in by as much, so as to
 * stay in their item. Where the new item replaces more than one, in a
 * selection, they are lowered instead, and the lines under them stay.
 */
function raise(doc: Text, lines: Lines, item: Item, to: number): ChangeSpec[] {
  if (item.number === null) return [];
  const changes: ChangeSpec[] = [];

  /** Moves the lines of `moved` after `after` in by `columns`. */
  const moveIn = (moved: Item, after: number, columns: number) => {
    for (let at = doc.lineAt(after).to; columns > 0 && at < doc.length; ) {
      const { from, to: end } = doc.lineAt(at + 1);
      const line = lines.get(from);
      const place = line?.containers.indexOf(moved) ?? -1;
      if (!line || place < 0) break;
      const marker = line.markers[place];
      const insert = " ".repeat(columns);
      if (marker) changes.push({ from: marker.to, insert });
      at = end;
    }
  };

  let counted = item.number;
  let number = nextNumber(item.number);
  // What is under the break goes to the new item.
  moveIn(item, to, number.length - item.number.length);
  const { items } = item.list;
  for (const after of items.slice(items.indexOf(item) + 1)) {
    const typed = after.number!;
    if (Number.parseInt(typed, 10) !== Number.parseInt(counted, 10) + 1) break;
    counted = typed;
    if (after.from < to) continue;
    const raised = nextNumber(
      typed,
      Number.parseInt(number, 10) + 1 - Number.parseInt(typed, 10),
    );
    number = raised;
    if (raised === typed) continue;
    const end = after.from + typed.length;
    changes.push({ from: after.from, to: end, insert: raised });
    moveIn(after, after.from, raised.length - typed.length);
  }
  return changes;
}

/**
 * Deletes the marker that the cursor is just after, which takes the line out
 * of that quote or item. A line that goes on with a quote's paragraph would
 * stay in the quote without its marker, and nothing would be seen to change: it
 * is joined to the line above instead.
 */
export const deleteMarker: StateCommand = ({ state, dispatch }) => {
  const { head, empty } = state.selection.main;
  const line = empty ? asTyped(state, containedLineAt(state, head)) : undefined;
  if (!line) return false;
  const { containers, markers } = line;
  // Just before a number, what ends there is the marker before it, with any
  // indentation of the number's own.
  const before = markers.findIndex(
    ({ from, shown }) => shown?.from === head && from < head,
  );
  const place =
    before < 0 ? markers.findLastIndex(({ to }) => to === head) : before - 1;
  const from = markers[place]?.from ?? line.from;
  if (place < 0 && before < 0) return false;

  const container: Container | undefined = containers[place];
  const stays = () => {
    if (!container) return true;
    if (startsOn(container, line)) return false;
    const without = state.update({ changes: { from, to: head } }).state;
    const left = containedLineAt(without, from)?.containers ?? [];
    return left.some((other) => other.from === container.from);
  };
  const joins = line.from > 0 && stays();
  dispatch(
    state.update({
      changes: { from: joins ? line.from - 1 : from, to: head },
      scrollIntoView: true,
      userEvent: "delete.backward.marker",
    }),
  );
  return true;
};

/**
 * Deletes forward from the end of a line to the text of the next one, where
 * that has markers, so that they aren't left in the middle of a line.
 */
export const joinContainedLine: StateCommand = ({ state, dispatch }) => {
  const { head, empty } = state.selection.main;
  if (!empty || head !== state.doc.lineAt(head).to) return false;
  if (head === state.doc.length) return false;
  const marker = containedLineAt(state, head + 1)?.markers.at(-1);
  if (!marker) return false;

  dispatch(
    state.update({
      changes: { from: head, to: marker.to },
      scrollIntoView: true,
      userEvent: "delete.forward",
    }),
  );
  return true;
};

/**
 * Moves the cursor, or the selection's head if it `extends` it, back over
 * markers that don't show, from just after them: to the end of the line above,
 * if any, or into the number that they come after.
 */
const overMarkers =
  ({ extends: extended }: { extends: boolean }): Command =>
  (view) => {
    const { state } = view;
    const { main } = state.selection;
    if (!main.empty && !extended) return false;
    const line = containedLineAt(state, main.head);
    if (!line) return false;
    const next = view.moveByChar(main, false).head;
    const hidden = hiddenMarkers(line).find(
      ({ from, to }) => from <= next && next < to,
    );
    if (!hidden) return false;

    if (hidden.from === 0) return true;
    const head = hidden.from - 1;
    view.dispatch({
      selection: { anchor: extended ? main.anchor : head, head },
      scrollIntoView: true,
      userEvent: "select",
    });
    return true;
  };

/** What each of an editor's commands tries first, for markers. */
const TRIED_FIRST = new Map<Command, Command>([
  [cursorCharLeft, overMarkers({ extends: false })],
  [cursorGroupLeft, overMarkers({ extends: false })],
  [selectCharLeft, overMarkers({ extends: true })],
  [selectGroupLeft, overMarkers({ extends: true })],
  [deleteCharBackward, deleteMarker],
  [deleteGroupBackward, deleteMarker],
  [deleteLineBoundaryBackward, deleteMarker],
  [deleteCharForward, joinContainedLine],
  [deleteGroupForward, joinContainedLine],
  [deleteLineBoundaryForward, joinContainedLine],
  [deleteToLineEnd, joinContainedLine],
]);

/** `bindings`, whose commands take a marker as one with what stands for it. */
export function markerKeymap(bindings: readonly KeyBinding[]): KeyBinding[] {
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
 * Keeps both ends of the selection out of markers that don't show: see the
 * module's docs. Only a selection of all the text, made at once, starts before
 * them.
 */
const heldOutside = EditorState.transactionFilter.of((tr) => {
  if (!tr.selection && !tr.docChanged) return tr;
  const { state } = tr;
  const { main } = state.selection;
  const all = main.anchor === 0 && main.head === state.doc.length;
  if (all && !main.empty && !tr.isUserEvent("select.pointer")) return tr;

  const after = (pos: number) => {
    const line = containedLineAt(state, pos);
    const hidden = line ? hiddenMarkers(line) : [];
    return hidden.find(({ from, to }) => from <= pos && pos < to)?.to ?? pos;
  };
  const anchor = after(main.anchor);
  const head = after(main.head);
  if (anchor === main.anchor && head === main.head) return tr;
  // With the column that Up and Down keep to.
  const moved = EditorSelection.range(anchor, head, main.goalColumn);
  return [tr, { selection: EditorSelection.create([moved]), sequential: true }];
});

/**
 * Stops a deletion back from the cursor, in a line's text, at the last quote's
 * marker, bullet or indentation before it. `deleteMarker` takes that from just
 * after it. A number before the cursor may go, as text.
 */
const deletedToText = EditorState.transactionFilter.of((tr) => {
  const { startState } = tr;
  const { head, empty } = startState.selection.main;
  if (!tr.isUserEvent("delete.backward") || !empty) return tr;
  if (tr.isUserEvent("delete.backward.marker")) return tr;
  const markers = containedLineAt(startState, head)?.markers ?? [];
  const start = markers.findLast(({ to, shown }) => !shown && to < head)?.to;
  if (start === undefined || !tr.changes.touchesRange(0, start - 1)) return tr;
  return {
    changes: { from: start, to: head },
    scrollIntoView: true,
    userEvent: "delete.backward",
  };
});

/** Keeps the cursor and deletions out of markers: see the module's docs. */
export const outsideMarkers = [heldOutside, deletedToText];
