/** Whether `e` is visible in its disclosure and through its ancestors. */
export function inShown(e: Element): boolean {
  if (e.closest("[hidden]")) return false;
  for (let child: Element | null = e; child; child = child.parentElement) {
    const parent: Element | null = child.parentElement;
    if (
      parent?.matches("details:not([open])") &&
      child !== parent.querySelector("summary")
    ) {
      return false;
    }
  }
  return true;
}

/** The visible words of `e`. */
export function shownText(e: Element): string {
  const copy = e.cloneNode(true) as Element;
  for (const hidden of copy.querySelectorAll(
    "[hidden], details:not([open]) > :not(summary)",
  )) {
    hidden.remove();
  }
  return copy.textContent ?? "";
}
