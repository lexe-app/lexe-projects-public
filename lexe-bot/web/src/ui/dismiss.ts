/**
 * Calls `close` on a pointerdown outside each of `roots`, to dismiss a popup.
 * Returns the cleanup, so an `$effect` can return it:
 *
 *     $effect(() => {
 *       if (open) return dismissOnOutsidePointer([root], () => (open = false));
 *     });
 */
export function dismissOnOutsidePointer(
  roots: HTMLElement[],
  close: () => void,
): () => void {
  const onpointerdown = (e: PointerEvent) => {
    const inside = roots.some((root) => root.contains(e.target as Node));
    if (!inside) close();
  };
  document.addEventListener("pointerdown", onpointerdown);
  return () => document.removeEventListener("pointerdown", onpointerdown);
}
