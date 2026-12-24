import { mount, unmount } from "svelte";
import ConfirmDialog from "./ConfirmDialog.svelte";

export interface ConfirmOptions {
  /** A question naming the action, e.g. "Revoke laptop?". */
  title: string;
  /** One sentence on the consequence. */
  body?: string;
  /** The confirm button's label, e.g. "Revoke". */
  confirmLabel: string;
  /** The other button's label. Defaults to "Cancel". */
  cancelLabel?: string;
  /** Styles the confirm button as destructive. Defaults to `true`. */
  danger?: boolean;
  /**
   * Answers in the user's place, and closes the dialog, once it resolves
   * before they do: as when the question no longer stands.
   */
  settled?: Promise<boolean>;
}

/**
 * A styled replacement for `confirm()`: shows a modal dialog and resolves
 * with whether the user confirmed. For example:
 *
 *     const ok = await confirmDialog({
 *       title: "Revoke laptop?",
 *       body: "Apps using it stop working right away.",
 *       confirmLabel: "Revoke",
 *     });
 */
export function confirmDialog({
  settled,
  ...options
}: ConfirmOptions): Promise<boolean> {
  return new Promise((resolve) => {
    let open = true;
    const answer = (confirmed: boolean) => {
      if (!open) return;
      open = false;
      unmount(dialog);
      resolve(confirmed);
    };
    const dialog = mount(ConfirmDialog, {
      target: document.body,
      props: { ...options, onclose: answer },
    });
    settled?.then(answer);
  });
}
