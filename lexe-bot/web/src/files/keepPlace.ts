/**
 * Keeps the reader's place in a text while its lines are laid out anew: the
 * line at the top of the view, and the caret if it was in view.
 */

/** A text's box, and what it scrolls in. */
interface Layout {
  box: HTMLElement;
  /** The file's head, which stays over the text. */
  head: HTMLElement;
  /** What scrolls the page. */
  scroller: HTMLElement;
}

/** Where the caret is in the window, its glyphs' height tall. */
interface Caret {
  x: number;
  top: number;
  bottom: number;
}

/**
 * Has `relayout` lay the text out anew, with the line at the top of the view
 * at the same height after as before. While the text is `edited`, a caret
 * that was in view stays in view, even if that line then moves.
 */
export async function keepPlace(
  layout: Layout,
  edited: boolean,
  relayout: () => Promise<void>,
): Promise<void> {
  const { box, scroller } = layout;
  // Wrapped text has no sideways, and a line is found by its start.
  if (box.scrollLeft) box.scrollLeft = 0;

  const line = topLine(layout);
  const top = line && rectOf(line)?.top;
  const caret = edited ? caretIn(box) : undefined;
  const caretShown = !!caret && shows(caret, shown(layout));

  // A browser that anchors the page to what is under the text would move it
  // too, at a moment of its own.
  scroller.style.setProperty("overflow-anchor", "none");
  requestAnimationFrame(() =>
    requestAnimationFrame(() =>
      scroller.style.removeProperty("overflow-anchor"),
    ),
  );
  await relayout();

  const now = line && rectOf(line)?.top;
  if (top !== undefined && now !== undefined) scrollBy(scroller, now - top);
  if (caretShown) showCaret(layout);
}

/**
 * The first character of the first row that shows whole under the head, or of
 * the next row that has one, if the browser can tell.
 */
function topLine({ box, head }: Layout): Range | undefined {
  const { left, top } = contentBox(box);
  const under = head.getBoundingClientRect().bottom;
  const height = rowHeight(box);
  const at = (y: number) => {
    const point = positionAt(left + 1, y);
    if (!point || !box.contains(point.node)) return;
    for (const range of charactersFrom(box, point.node, point.offset)) {
      // Neither a line end nor a `<br>`, which some engines give no box.
      if (/^[\r\n]?$/.test(range.toString())) continue;
      if (rectOf(range)) return range;
    }
  };

  const first = at(Math.max(top, under) + height / 2);
  const rect = first && rectOf(first);
  if (!rect) return;
  // The head may cover some of that row: then the next is the first whole
  // one. Found from this row, as rows aren't quite as tall as the style says,
  // which adds up over a long text. A pixel is left for rounding.
  const middle = (rect.top + rect.bottom) / 2;
  if (middle - height / 2 >= under - 1) return first;
  return at(middle + height) ?? first;
}

/** The place in the text at a point of the window. */
function positionAt(
  x: number,
  y: number,
): { node: Node; offset: number } | undefined {
  const position = document.caretPositionFromPoint?.(x, y);
  if (position) return { node: position.offsetNode, offset: position.offset };
  const range = document.caretRangeFromPoint?.(x, y);
  return range
    ? { node: range.startContainer, offset: range.startOffset }
    : undefined;
}

/**
 * Each character in `box` at or after a place in it, and each `<br>`, which
 * ends a line too. It is one range, moved along.
 */
function* charactersFrom(
  box: HTMLElement,
  node: Node,
  offset: number,
): Generator<Range> {
  const from = document.createRange();
  from.setStart(node, offset);
  const range = document.createRange();
  const walker = document.createTreeWalker(
    box,
    NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT,
  );
  for (let next = walker.nextNode(); next; next = walker.nextNode()) {
    if (next !== node && from.comparePoint(next, 0) < 0) continue;
    if (next instanceof Text) {
      let at = next === node ? offset : 0;
      while (at < next.length) {
        // A character outside the basic plane is two units long.
        const end =
          at + String.fromCodePoint(next.data.codePointAt(at)!).length;
        range.setStart(next, at);
        range.setEnd(next, end);
        yield range;
        at = end;
      }
    } else if (next.nodeName === "BR") {
      range.selectNode(next);
      yield range;
    }
  }
}

/** The first box of `range` that has a height. */
function rectOf(range: Range): DOMRect | undefined {
  return [...range.getClientRects()].find((rect) => rect.height > 0);
}

/** Where the caret is, if it is in `box`. */
function caretIn(box: HTMLElement): Caret | undefined {
  const selection = getSelection();
  const node = selection?.focusNode;
  if (!node || !box.contains(node)) return;
  const offset = selection.focusOffset;

  // By the next character, line ends too, which has the caret at its start:
  // at a line's start, engines give the place itself no box, or one at the
  // end of the line before.
  const next = charactersFrom(box, node, offset).next().value;
  const range = document.createRange();
  range.setStart(node, offset);
  const rect = (next && rectOf(next)) ?? rectOf(range);
  if (rect) return { x: rect.left, top: rect.top, bottom: rect.bottom };

  // At the text's end, by the last character's end.
  range.setStart(box, 0);
  range.setEnd(node, offset);
  const last = [...range.getClientRects()].findLast((r) => r.height > 0);
  return last && { x: last.right, top: last.top, bottom: last.bottom };
}

/** A span of the window's height. */
interface Span {
  top: number;
  bottom: number;
}

/** Where the text can show: under the head, down to the page's foot. */
function shown({ head, scroller }: Layout): Span {
  const { top } = scroller.getBoundingClientRect();
  return {
    top: head.getBoundingClientRect().bottom,
    bottom: top + scroller.clientHeight,
  };
}

/**
 * Where the browser itself brings a caret to: that, less what the page
 * keeps clear at its foot, for the bars there.
 */
function clear(layout: Layout): Span {
  const { top, bottom } = shown(layout);
  // Not the scroll padding, which is none while a bar has the focus.
  const foot = Number.parseFloat(
    getComputedStyle(layout.scroller).getPropertyValue("--foot"),
  );
  return { top, bottom: bottom - (foot || 0) };
}

/** Whether any of the caret's row is in `span`. */
function shows(caret: Caret, { top, bottom }: Span): boolean {
  return caret.bottom > top && caret.top < bottom;
}

/** Scrolls by the least that shows the caret's whole row, and its column. */
function showCaret(layout: Layout) {
  const { box, scroller } = layout;
  const caret = caretIn(box);
  if (!caret) return;

  const { top, bottom } = clear(layout);
  if (caret.top < top || caret.bottom > bottom) {
    const middle = (caret.top + caret.bottom) / 2;
    const half = rowHeight(box) / 2;
    scrollBy(scroller, past(middle - half, middle + half, top, bottom));
  }
  const { left, right } = contentBox(box);
  // The caret is a pixel wide.
  const sideways = past(caret.x, caret.x + 1, left, right);
  if (sideways) box.scrollLeft += sideways;
}

/** How far `start` to `end` is before `from` (below 0) or past `to`. */
function past(start: number, end: number, from: number, to: number): number {
  if (start < from) return start - from;
  return Math.max(0, end - to);
}

function scrollBy(scroller: HTMLElement, by: number) {
  if (!by) return;
  // To a whole pixel: some engines cut the rest off, and the page would creep
  // up with each change of the layout.
  const top = Math.round(scroller.scrollTop + by);
  scroller.scrollTo({ top, behavior: "instant" });
}

/** The edges, in the window, of what `box` holds, inside its padding. */
function contentBox(box: HTMLElement) {
  const rect = box.getBoundingClientRect();
  const style = getComputedStyle(box);
  const left = rect.left + box.clientLeft;
  return {
    left: left + Number.parseFloat(style.paddingLeft),
    right: left + box.clientWidth - Number.parseFloat(style.paddingRight),
    top: rect.top + box.clientTop + Number.parseFloat(style.paddingTop),
  };
}

const rowHeight = (box: HTMLElement) =>
  Number.parseFloat(getComputedStyle(box).lineHeight);
