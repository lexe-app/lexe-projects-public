/**
 * While `form` shows, keeps the page it is on from ending above the bottom
 * of the view. So when the form gets shorter, nothing above the change
 * moves, and the room left is empty space at the page's end. What of it is
 * scrolled out of sight is gone, and all of it once the form closes.
 */
export function holdPage(form: HTMLElement) {
  let scroller = form.parentElement;
  while (scroller && getComputedStyle(scroller).overflowY !== "auto") {
    scroller = scroller.parentElement;
  }
  const content = scroller?.lastElementChild;
  if (!scroller || !(content instanceof HTMLElement)) return;
  const page = scroller;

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
