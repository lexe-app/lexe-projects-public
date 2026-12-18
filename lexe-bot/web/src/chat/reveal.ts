/**
 * Whether click `e` on a message shows or hides its actions: a tap on a
 * touch screen, which has no hover to show them, and not on a control or a
 * link of the message's own.
 */
export function tapsActions(e: MouseEvent): boolean {
  const on = e.target instanceof Element ? e.target : null;
  return (
    matchMedia("(hover: none)").matches &&
    !on?.closest("a, button, input, textarea, summary")
  );
}
