/**
 * The page's one edit of a file's text: what a move off the page asks about
 * first, and how the text goes between the file and the box it is edited in.
 */

import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { confirmDialog } from "../ui/confirm";

class Edits {
  /** The edited file's home as it was at Edit; null while none is edited. */
  home = $state.raw<HomeView | null>(null);
  /** The edited file's name. */
  name = $state("");
  /** Whether the text has changes that aren't saved. */
  unsaved = $state(false);
  /** Whether a save is under way. */
  saving = $state(false);
}

export const edits = new Edits();

/** The largest text that may be edited, in bytes: past it, typing lags. */
export const MAX_EDIT = 512 * 1024;

/** The text being edited, and what was last selected in it. */
let place:
  | { box: HTMLElement; selected?: Parameters<Selection["setBaseAndExtent"]> }
  | undefined;

/** Notes what is selected in `box`, while it has the focus. */
export function notePlace(box: HTMLElement) {
  if (document.activeElement !== box) return;
  place = { box };
  const s = getSelection();
  if (s?.anchorNode && s.focusNode && box.contains(s.anchorNode)) {
    place.selected = [s.anchorNode, s.anchorOffset, s.focusNode, s.focusOffset];
  }
}

/**
 * Puts a caret that is at the end of a text node, after a line end, at the
 * start of the text node that follows: the same place in the text. Firefox
 * leaves a caret there after some deletions, such as a Backspace that takes
 * away the line end of an Enter, which Firefox keeps as a text node of its
 * own. It then scrolls to the caret as if the caret's offset were in the node
 * that follows, as far into that node as this node is long, and its forward
 * Delete takes nothing away from there.
 */
export function settleCaret() {
  const selection = getSelection();
  const node = selection?.focusNode;
  const next = node?.nextSibling;
  if (
    selection?.isCollapsed &&
    node instanceof Text &&
    next instanceof Text &&
    selection.focusOffset === node.length &&
    node.data.endsWith("\n")
  ) {
    selection.collapse(next, 0);
  }
}

/**
 * Gives the text at `at` the focus, and what was selected in it, with the
 * page scrolled to `top`.
 */
function resume(at: typeof place, top = scrollerOf(at)?.scrollTop) {
  if (!at?.box.isConnected) return;
  at.box.focus({ preventScroll: true });
  if (at.selected) getSelection()?.setBaseAndExtent(...at.selected);
  scrollerOf(at)?.scrollTo({ top, behavior: "instant" });
}

const scrollerOf = (at: typeof place) => at?.box.closest(".files");

/**
 * Whether a dialog is open over `at`: one that doesn't hold it, as a
 * question does, unlike the panel that holds the text.
 */
export function dialogOver(at: Element | null | undefined): boolean {
  const open = document.querySelectorAll("dialog[open]");
  return [...open].some((dialog) => !dialog.contains(at ?? null));
}

/**
 * Whether the focus is the editor's to move: within `from`, or nowhere, as
 * after a button that had it left the page or was disabled. Elsewhere, or
 * in a dialog, the user has put it there.
 */
export function focusStrays(from: HTMLElement | undefined): boolean {
  const at = document.activeElement;
  const lost = !at || at === document.body || !!from?.contains(at);
  return lost && !dialogOver(from);
}

/**
 * Gives the text being edited back the focus that a button within `from`
 * took, but not from where the user has put it since.
 */
export function refocus(from: HTMLElement | undefined) {
  if (focusStrays(from)) resume(place);
}

/**
 * Asks a question over the text being edited. If the answer is `stay`, the
 * focus, the selection and the page's scroll position are then as before.
 */
export async function askOver<T>(ask: () => Promise<T>, stay: T): Promise<T> {
  if (place) notePlace(place.box);
  const was = place;
  const top = scrollerOf(was)?.scrollTop;

  const answer = await ask();
  if (answer === stay) resume(was, top);
  return answer;
}

/** Asks whether changes that aren't saved may go. */
export function discardChanges(): Promise<boolean> {
  const ask = () =>
    confirmDialog({
      title: "Discard changes?",
      body: `Your changes to ${edits.name} aren't saved.`,
      confirmLabel: "Discard",
      cancelLabel: "Keep editing",
    });
  return askOver(ask, false);
}

/**
 * Asks whether the page may go while a save is under way. If the save ends
 * first, the page goes if the text is saved, and else stays.
 */
export async function stillSaving(): Promise<boolean> {
  let unwatch = () => {};
  const settled = new Promise<boolean>((resolve) => {
    unwatch = $effect.root(() => {
      $effect(() => {
        if (!edits.saving) resolve(!edits.unsaved);
      });
    });
  });
  const ask = () =>
    confirmDialog({
      title: `${edits.name} is still saving`,
      body: "If you leave now and the save fails, your changes are lost.",
      confirmLabel: "Leave",
      cancelLabel: "Stay",
      settled,
    });
  const leave = await askOver(ask, false);
  unwatch();
  return leave;
}

/**
 * The lines that show in `box`, joined by line ends. A browser parts lines
 * by a line end in the text, by a `<br>`, or by putting a line in a `<div>`
 * of its own, as each sees fit. In all of them, the last line end of what
 * the box holds shows no line: it ends the line before it, or it is a filler
 * that gives an empty last line its height. So it is no part of the text
 * here, and `mended` gives a file its own back.
 */
export function readText(box: HTMLElement): string {
  let text = "";
  /** Whether a `<div>` has ended, so that what follows starts a new line. */
  let ended = false;
  /** Starts a new line, unless the text is at the start of one. */
  const startLine = () => {
    if (text && !text.endsWith("\n")) text += "\n";
    ended = false;
  };
  const walk = (node: Node) => {
    for (const child of node.childNodes) {
      if (child instanceof Text) {
        if (!child.data) continue;
        if (ended) startLine();
        text += child.data;
      } else if (child.nodeName === "BR") {
        if (ended) startLine();
        text += "\n";
      } else if (child.nodeName === "DIV") {
        startLine();
        walk(child);
        ended = true;
      } else walk(child);
    }
  };

  if (box.firstElementChild) walk(box);
  else text = box.textContent ?? "";
  return text.endsWith("\n") ? text.slice(0, -1) : text;
}

const WINDOWS = "\r\n";
const BYTE_ORDER_MARK = "\ufeff";

/**
 * Whether all of `text`'s line ends are Windows', by the core's own rule for
 * a save: it has some, and no `\r` or `\n` outside them.
 */
export function isWindows(text: string): boolean {
  return text.includes(WINDOWS) && !/\r(?!\n)|(^|[^\r])\n/.test(text);
}

/**
 * `text` as the box holds it: Windows' line ends as plain ones, as a browser
 * takes the `\r` for a character of its own, and Enter puts none; and without
 * a byte-order mark, which no one sees go, and a save puts back.
 */
export function toBox(text: string): string {
  const unmarked = text.startsWith(BYTE_ORDER_MARK) ? text.slice(1) : text;
  return isWindows(text) ? unmarked.replaceAll(WINDOWS, "\n") : unmarked;
}

/**
 * The box's `text`, as `readText` gives it, with the last line end of `was`,
 * the file's text in the box at Edit, if it had one: in a box it shows no
 * line, so no edit there can take it from the file.
 */
export function mended(text: string, was: string): string {
  return was.endsWith("\n") ? `${text}\n` : text;
}

/**
 * The box's `text`, mended, as the file is to have it: with the line ends
 * and the byte-order mark of `was`, the file's text before. Only for a write
 * that replaces the file whatever it holds: the core's save does this itself.
 */
export function toFile(text: string, was: string): string {
  const whole = isWindows(was) ? text.replace(/\r\n|\r|\n/g, WINDOWS) : text;
  const dropped =
    was.startsWith(BYTE_ORDER_MARK) && !whole.startsWith(BYTE_ORDER_MARK);
  return dropped ? BYTE_ORDER_MARK + whole : whole;
}
