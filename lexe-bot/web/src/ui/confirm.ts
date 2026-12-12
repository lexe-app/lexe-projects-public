import { mount, unmount } from "svelte";
import ConfirmDialog from "./ConfirmDialog.svelte";

export interface ConfirmOptions {
  /** A question naming the action, e.g. "Revoke laptop?". */
  title: string;
  /** One sentence on the consequence. */
  body?: string;
  /** The confirm button's label, e.g. "Revoke". */
  confirmLabel: string;
  /** Styles the confirm button as destructive. Defaults to `true`. */
  danger?: boolean;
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
export function confirmDialog(options: ConfirmOptions): Promise<boolean> {
  return new Promise((resolve) => {
    const dialog = mount(ConfirmDialog, {
      target: document.body,
      props: {
        ...options,
        onclose: (confirmed: boolean) => {
          unmount(dialog);
          resolve(confirmed);
        },
      },
    });
  });
}
