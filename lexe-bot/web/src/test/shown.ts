/** What a page shows, less what stands in a hidden box of it. */

/** Whether `e` is neither hidden nor in a hidden box. */
export const inShown = (e: Element) => !e.closest("[hidden]");

/** The words of `e` that show. */
export function shownText(e: Element): string {
  const copy = e.cloneNode(true) as Element;
  for (const hidden of copy.querySelectorAll("[hidden]")) hidden.remove();
  return copy.textContent ?? "";
}
