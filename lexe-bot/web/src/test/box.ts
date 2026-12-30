/**
 * The composer's message box in a test: found, read, filled and typed into as
 * a person would. The one place that knows the box is a CodeMirror editor,
 * whose editable element has the box's id.
 *
 * None of these flush Svelte, whose copy a test that resets its modules
 * imports afresh: the test flushes its own.
 */

import { EditorView } from "@codemirror/view";
import { vi } from "vitest";

/** The box: the editor's editable element. */
export const BOX = "#composer-text";

/** The editor whose box is `box`. */
function editorOf(box: Element): EditorView {
  const editor = EditorView.findFromDOM(box as HTMLElement);
  if (!editor) throw new Error(`Not the message box: ${box.outerHTML}`);
  return editor;
}

/** Whether `field` is the box, rather than a form control. */
export function isBox(field: Element): boolean {
  return field.matches(BOX);
}

/** The box's text. */
export function boxText(box: Element): string {
  return editorOf(box).state.doc.toString();
}

/** The box's selection, from its start to its end. */
export function boxSelection(box: Element): [number, number] {
  const { from, to } = editorOf(box).state.selection.main;
  return [from, to];
}

/** The words the box shows while empty, as screen readers hear them. */
export function boxPlaceholder(box: Element): string | null {
  return box.getAttribute("aria-placeholder");
}

/** Whether the box takes typing. */
export function boxEditable(box: Element): boolean {
  return box.getAttribute("contenteditable") === "true";
}

/** How far from its edges the box keeps the cursor it scrolls into view. */
export function boxCursorMargin(box: Element): { x: number; y: number } {
  const editor = editorOf(box);
  // The editor's own class, which a test that resets its modules imports
  // afresh.
  const View = editor.constructor as typeof EditorView;
  return editor.state.facet(View.cursorScrollMargin);
}

/** Replaces the box's text with `text`, as typing over all of it does. */
export function fillBox(box: Element, text: string): void {
  const editor = editorOf(box);
  editor.dispatch({
    changes: { from: 0, to: editor.state.doc.length, insert: text },
    selection: { anchor: text.length },
    userEvent: "input.type",
  });
}

/** Types `text` over the box's selection, as a person would. */
export function typeInBox(box: Element, text: string): void {
  const editor = editorOf(box);
  editor.dispatch(editor.state.replaceSelection(text), {
    userEvent: "input.type",
  });
}

/** Selects the box's text from `from` to `to`, as a person would. */
export function selectInBox(box: Element, from: number, to = from): void {
  editorOf(box).dispatch({
    selection: { anchor: from, head: to },
    userEvent: "select",
  });
}

/** Types `value` into `field`: the box, or a form control. */
export function fillField(field: Element, value: string): void {
  if (isBox(field)) {
    fillBox(field, value);
    return;
  }
  (field as HTMLInputElement).value = value;
  field.dispatchEvent(new Event("input", { bubbles: true }));
}

/** Focuses the box, once the editor has taken focus, a moment after. */
export async function focusBox(box: HTMLElement): Promise<void> {
  box.focus();
  await vi.waitFor(() => {
    if (!box.closest(".cm-focused")) throw new Error("Not focused yet");
  });
}

/**
 * An element the page takes for the box, inside a `.composer`, for a test
 * that shows none.
 */
export function standInBox(): HTMLElement {
  const box = document.createElement("div");
  box.setAttribute("role", "textbox");
  box.contentEditable = "true";
  box.tabIndex = 0;
  return box;
}
