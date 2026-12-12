/**
 * Calls `close` on a pointerdown outside `root`, to dismiss a popup. Returns
 * the cleanup, so an `$effect` can return it:
 *
 *     $effect(() => {
 *       if (open) return dismissOnOutsidePointer(root, () => (open = false));
 *     });
 */
export function dismissOnOutsidePointer(
  root: HTMLElement,
  close: () => void,
): () => void {
  const onpointerdown = (e: PointerEvent) => {
    if (!root.contains(e.target as Node)) close();
  };
  document.addEventListener("pointerdown", onpointerdown);
  return () => document.removeEventListener("pointerdown", onpointerdown);
}
