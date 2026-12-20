/**
 * How far to move a popup sideways, its box from `left` to `right`, to keep it
 * in a page `width` wide: 0 where it is in, else as far as puts it `margin`
 * inside the edge it passed. One wider than the page less its margins keeps
 * its left edge in.
 */
export function shiftInside(
  { left, right }: { left: number; right: number },
  width: number,
  margin: number,
): number {
  if (left >= 0 && right <= width) return 0;
  const lastLeft = width - margin - (right - left);
  return Math.max(margin, Math.min(left, lastLeft)) - left;
}
