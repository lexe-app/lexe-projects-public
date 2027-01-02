/**
 * While `form` shows, keeps the page it is on from ending above the bottom
 * of the view. So when the form gets shorter, nothing above the change
 * moves, and the room left is empty space at the page's end. What of it is
 * scrolled out of sight is gone, and all of it once the form closes.
 */
export function holdPage(form: HTMLElement) {
  const page = pageOf(form);
  const content = page?.lastElementChild;
  if (!page || !(content instanceof HTMLElement)) return;

  const hold = () => {
    const { scrollTop, clientHeight, scrollHeight } = page;
    // A page pulled past its end, as Safari lets it, is no longer for that.
    const end = Math.min(scrollTop + clientHeight, scrollHeight);
    const top =
      content.getBoundingClientRect().top -
      page.getBoundingClientRect().top +
      scrollTop;
    content.style.minHeight = `${end - top}px`;
  };
  // Its least height is what it is held at, so it mustn't shrink to that, not
  // even for a frame. Under reduced motion every change of style is a short
  // transition, which would start from the old value.
  content.style.transitionProperty = "none";
  content.style.flexShrink = "0";
  hold();
  page.addEventListener("scroll", hold, { passive: true });
  const resized = new ResizeObserver(hold);
  resized.observe(page);
  return () => {
    page.removeEventListener("scroll", hold);
    resized.disconnect();
    content.style.minHeight = content.style.flexShrink = "";
    content.style.transitionProperty = "";
  };
}

/** The page `element` is on: what scrolls it. */
export function pageOf(element: HTMLElement): HTMLElement | null {
  let page = element.parentElement;
  while (page && getComputedStyle(page).overflowY !== "auto") {
    page = page.parentElement;
  }
  return page;
}
