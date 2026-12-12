/**
 * Brief notices, which `Toaster` shows at the top of the screen: the app's
 * one way to say something in passing.
 *
 *     toast({ message: "Copied", tone: "success" });
 */

export interface ToastOptions {
  message: string;
  tone?: "info" | "success" | "error";
  /** How long it shows, not counting time hovered or focused. */
  timeoutMs?: number;
}

export interface Toast extends ToastOptions {
  id: number;
  timeoutMs: number;
}

/** A new toast past this many closes the oldest. */
const MAX_TOASTS = 3;

/** The toasts showing, oldest first. */
export const toasts = $state<Toast[]>([]);
let nextId = 0;

/** Shows a toast. Returns its id, for `dismissToast`. */
export function toast(options: ToastOptions): number {
  const id = nextId++;
  const timeoutMs =
    options.timeoutMs ?? (options.tone === "error" ? 8000 : 4000);
  toasts.push({ ...options, id, timeoutMs });
  if (toasts.length > MAX_TOASTS) dismissToast(toasts[0].id);
  return id;
}

export function dismissToast(id: number): void {
  const index = toasts.findIndex((t) => t.id === id);
  if (index !== -1) toasts.splice(index, 1);
}
