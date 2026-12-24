// Which subsection of a page of Settings its navbar marks, by how far the
// page is scrolled, as on the web.

import 'dart:math' show max, min;

/// A page's scrolling: how far down it is, its view's height, and its
/// content's.
typedef PageScroll = ({double scrolled, double height, double content});

/// Which of the places at `tops`, in pixels below the top of `view`, is in
/// view: the first whose top is in the view's first quarter, else the last
/// above it, else the first. Over the last of the scrolling, as much as the
/// view is high, the quarter moves down the view to its end: the last places
/// are too short to rise to the top, and so each has its turn, the last at
/// the end.
int inView(List<double> tops, PageScroll view) {
  final (:scrolled, :height, :content) = view;
  final room = max(content - height, 0.0);
  final span = min(room, height);
  // Where the quarter begins: the view's top, until the last `span` of
  // scrolling takes it to the view's end.
  final line = span > 0
      ? height * max(scrolled - (room - span), 0.0) / span
      : 0.0;
  // A card that a click brought to the top may sit a fraction above it.
  final first = tops.indexWhere((top) => top >= line - 1);
  if (first >= 0 && tops[first] <= line + height / 4) return first;
  return max(tops.lastIndexWhere((top) => top < line), 0);
}

/// How far a scroll may move the page, in pixels, and say nothing yet.
const double _nudge = 24;

/// A subsection the user went to, by its `id`: the page is to be `scrolled`
/// that far for it, and has been as `nearest` to there as that, in pixels.
/// Once it gets there, `rest` is the subsection that [inView] has in view
/// there.
typedef Pin = ({String id, double scrolled, double nearest, String? rest});

/// `pin`, if it stays marked with the page `scrolled` that far, and with the
/// one at `seen` of the page's subsections, `ids`, in view by [inView].
///
/// On its way, it holds until the page is more than a nudge farther from
/// where it goes than it has been: the user has taken the page elsewhere. A
/// smaller scroll, such as the last of a trackpad's, doesn't stop it.
///
/// Once there, it holds until the page, scrolled past a nudge, comes to mark
/// that subsection by itself or leaves it behind: while `seen` is between
/// `rest` and the subsection, short of the subsection. So the mark never
/// moves against the scroll.
Pin? keepPin(
  Pin pin, {
  required double scrolled,
  required int seen,
  required List<String> ids,
}) {
  final (:id, scrolled: goal, :nearest, :rest) = pin;
  final left = (scrolled - goal).abs();
  if (rest == null) {
    if (left <= 1) {
      return (id: id, scrolled: goal, nearest: left, rest: ids[seen]);
    }
    if (left > nearest + _nudge) return null;
    return (id: id, scrolled: goal, nearest: min(left, nearest), rest: null);
  }
  if (left <= _nudge) return pin;
  final fromSeen = seen - ids.indexOf(id);
  final fromRest = ids.indexOf(rest) - ids.indexOf(id);
  final coming =
      fromSeen != 0 &&
      fromSeen.sign == fromRest.sign &&
      fromSeen.abs() <= fromRest.abs();
  return coming ? pin : null;
}
