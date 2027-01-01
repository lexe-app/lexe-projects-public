// A list's pages: Previous, the page numbers, and Next.

import 'dart:math' show max, min;

import 'package:flutter/material.dart';
import 'package:lexe_bot/files.dart' show pagerNumbers;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, Space;

/// The pages of a list, on one row under it: Previous, the page numbers, then
/// Next. The page shown is marked, and can't be pressed; a step past either
/// end is disabled, but stays in place, so that the pager holds still. Where
/// the words don't fit beside the numbers, Previous and Next are chevrons
/// alone; where those don't fit, the runs left out narrow, then the numbers,
/// then the chevrons, each alike on every page; then, on a page whose numbers
/// still don't fit, the room beside their digits; and past that the numbers
/// shrink whole.
class Pager extends StatelessWidget {
  const Pager({
    super.key,
    required this.page,
    required this.count,
    required this.start,
    required this.end,
    required this.onPage,
  });

  /// The page shown, from 1.
  final int page;

  /// How many pages there are.
  final int count;

  /// How far in from the pager's start Previous's chevron starts, and from
  /// its end Next's ends, to line up with the list's glyphs.
  final double start;
  final double end;

  final ValueChanged<int> onPage;

  /// A tap area's side, and the least a tap area narrows to.
  static const double _tap = 44;
  static const double _least = 32;

  /// The side of the box a number shows in, wider only for more digits
  /// than fit.
  static const double _box = 36;

  /// The room each side of a number's digits in its cell, and the least.
  static const double _margin = Space.s200;
  static const double _leastMargin = 6;

  /// A run left out's width, and the least, its "…" with a hair each side.
  static const double _gap = 20;
  static const double _leastGap = 16;

  /// A chevron's size, beside its word and alone.
  static const double _chevron = 18;
  static const double _loneChevron = 22;

  /// How far in, of its size, the left chevron's glyph starts, and the right
  /// one's ends from its end.
  static const double _leftInset = 8.29 / 24;
  static const double _rightInset = 8.89 / 24;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final label = context.fonts.fontButton.copyWith(fontSize: Fonts.size200);
    final digits = label.copyWith(fontFeatures: [Fonts.featTabularNumbers]);
    // The page shown's number bolder than the rest.
    final shownDigits = digits.copyWith(
      fontVariations: [context.fonts.weightSemiBold],
    );
    final otherDigits = digits.copyWith(
      fontVariations: [context.fonts.weightNormal],
    );
    final scaler = MediaQuery.textScalerOf(context);
    double width(String text, TextStyle style) {
      final painter = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: TextDirection.ltr,
        textScaler: scaler,
      )..layout();
      try {
        return painter.width;
      } finally {
        painter.dispose();
      }
    }

    // A page's number's width, as it's drawn, the page shown's or not.
    final numberWidths = <(int, bool), double>{};
    double numberWidth(int n, bool shown) => numberWidths[(n, shown)] ??= width(
      "$n",
      shown ? shownDigits : otherDigits,
    );

    // The box a page's number shows in; and its cell, `cell` wide, but at
    // least its digits with `margin` each side, and the page shown's its box.
    double box(int n, bool shown) =>
        max(_box, numberWidth(n, shown) + 2 * Space.s100);
    double cellOf(int n, bool shown, double cell, double margin) {
      final least = numberWidth(n, shown) + 2 * margin;
      return max(cell, shown ? max(least, box(n, shown)) : least);
    }

    // Previous and Next with their words, each its chevron's glyph as far in
    // as the list's, and its word a space past it.
    final previousStart = this.start - _chevron * _leftInset;
    final nextEnd = this.end - _chevron * _rightInset;
    final previousWidth =
        previousStart +
        _chevron +
        Space.s100 +
        width("Previous", label) +
        Space.s300;
    final nextWidth =
        Space.s300 + width("Next", label) + Space.s100 + _chevron + nextEnd;

    // How wide page `on`'s numbers are, their cells `cell` wide with
    // `margin`, and the runs left out `run`; and the widest they are, on any
    // page: each of seven pages or fewer, else six and a run left out, as on
    // page 4, or on the fourth from the end, whose digits are the most.
    double numbersWidth(int on, double cell, double run, double margin) {
      var width = 0.0;
      for (final n in pagerNumbers(on, this.count)) {
        width += n == null ? run : cellOf(n, n == on, cell, margin);
      }
      return width;
    }

    double widest(double cell, double run, double margin) => max(
      numbersWidth(min(4, this.count), cell, run, margin),
      numbersWidth(max(1, this.count - 3), cell, run, margin),
    );

    // A button `size` large, else as large as its `padding` and child; with
    // `side`, outlined; with `disabled`, that colour while disabled.
    ButtonStyle style({
      Size? size,
      EdgeInsets padding = EdgeInsets.zero,
      BorderSide? side,
      Color? disabled,
    }) => TextButton.styleFrom(
      minimumSize: const Size(0, _box),
      fixedSize: size,
      padding: padding,
      side: side,
      disabledForegroundColor: disabled,
      // Its tap area fills its cell.
      tapTargetSize: MaterialTapTargetSize.padded,
      visualDensity: VisualDensity.standard,
      textStyle: label,
    );

    // A cell for page `n`, `cell` wide but at least as its digits need, with
    // `margin`. The page shown is the same button, so its digits sit as the
    // others' do, but disabled, outlined and bolder.
    Widget number(int n, double cell, double margin) {
      final shown = n == this.page;
      final width = cellOf(n, shown, cell, margin);
      final button = TextButton(
        onPressed: shown ? null : () => this.onPage(n),
        style: shown
            ? style(
                size: Size(box(n, shown), _box),
                // As a message being edited is outlined, to stand out from
                // the page.
                side: BorderSide(color: p.fgTertiary, width: 1.5),
                disabled: p.foreground,
              )
            : style(size: Size(min(width, box(n, shown)), _box)),
        child: Text(
          "$n",
          semanticsLabel: "Page $n",
          maxLines: 1,
          softWrap: false,
          style: shown ? shownDigits : otherDigits,
        ),
      );
      return SizedBox(
        width: width,
        height: _tap,
        child: Center(
          child: shown
              ? Semantics(
                  container: true,
                  selected: true,
                  label: "Page $n",
                  excludeSemantics: true,
                  child: button,
                )
              : button,
        ),
      );
    }

    // A run left out, `run` wide. Its style is set whole, as a button sets
    // its label's, so that its dots sit on the numbers' line.
    Widget skipped(double run) => ExcludeSemantics(
      child: SizedBox(
        width: run,
        child: DefaultTextStyle(
          style: label.copyWith(color: p.fgSecondary),
          child: const Text(
            "…",
            textAlign: TextAlign.center,
            maxLines: 1,
            softWrap: false,
          ),
        ),
      ),
    );

    Widget row(double cell, double run, double margin) => Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final n in pagerNumbers(this.page, this.count))
          n == null ? skipped(run) : number(n, cell, margin),
      ],
    );

    VoidCallback? to(int n) =>
        n >= 1 && n <= this.count ? () => this.onPage(n) : null;

    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: "Pages",
      child: LayoutBuilder(
        builder: (context, constraints) {
          final room = constraints.maxWidth;

          // Previous and Next with their words, the numbers in the middle.
          if (2 * (max(previousWidth, nextWidth) + Space.s200) +
                  widest(_tap, _gap, _margin) <=
              room) {
            return SizedBox(
              height: _tap,
              child: Row(
                children: [
                  Expanded(
                    child: Align(
                      alignment: Alignment.centerLeft,
                      child: TextButton(
                        onPressed: to(this.page - 1),
                        style: style(
                          padding: EdgeInsets.only(
                            left: previousStart,
                            right: Space.s300,
                          ),
                        ),
                        child: const Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Icon(LxIcons.chevronLeft, size: _chevron),
                            SizedBox(width: Space.s100),
                            Text("Previous"),
                          ],
                        ),
                      ),
                    ),
                  ),
                  row(_tap, _gap, _margin),
                  Expanded(
                    child: Align(
                      alignment: Alignment.centerRight,
                      child: TextButton(
                        onPressed: to(this.page + 1),
                        style: style(
                          padding: EdgeInsets.only(
                            left: Space.s300,
                            right: nextEnd,
                          ),
                        ),
                        child: const Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Text("Next"),
                            SizedBox(width: Space.s100),
                            Icon(LxIcons.chevronRight, size: _chevron),
                          ],
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            );
          }

          // The chevrons alone, their words as tooltips. Where even those
          // don't fit beside the widest numbers, the runs left out narrow
          // first, then the numbers, then the chevrons; and where this page's
          // numbers still don't fit, the room beside their digits.
          bool fits(double step, double cell, double run) =>
              2 * step + widest(cell, run, _margin) <= room;
          final run = _narrowed(_gap, _leastGap, (r) => fits(_tap, _tap, r));
          final cell = _narrowed(_tap, _least, (c) => fits(_tap, c, run));
          final step = _narrowed(_tap, _least, (s) => fits(s, cell, run));
          final margin = _narrowed(
            _margin,
            _leastMargin,
            (m) => 2 * step + numbersWidth(this.page, cell, run, m) <= room,
          );

          // A chevron, in the middle of its box but moved as far in as the
          // list's glyph: `shift` to the right.
          Widget lone(int n, String word, IconData icon, double shift) =>
              SizedBox(
                width: step,
                height: _tap,
                child: Center(
                  child: Tooltip(
                    message: word,
                    excludeFromSemantics: true,
                    child: TextButton(
                      onPressed: to(n),
                      style: style(size: Size(step, _box)),
                      child: Transform.translate(
                        offset: Offset(shift, 0),
                        child: Icon(
                          icon,
                          size: _loneChevron,
                          semanticLabel: word,
                        ),
                      ),
                    ),
                  ),
                ),
              );

          final centered = (step - _loneChevron) / 2;
          return SizedBox(
            height: _tap,
            child: Row(
              children: [
                lone(
                  this.page - 1,
                  "Previous",
                  LxIcons.chevronLeft,
                  this.start - centered - _loneChevron * _leftInset,
                ),
                Expanded(
                  child: Center(
                    // Narrower still than it was made for, it shrinks whole.
                    child: FittedBox(
                      fit: BoxFit.scaleDown,
                      child: row(cell, run, margin),
                    ),
                  ),
                ),
                lone(
                  this.page + 1,
                  "Next",
                  LxIcons.chevronRight,
                  centered + _loneChevron * _rightInset - this.end,
                ),
              ],
            ),
          );
        },
      ),
    );
  }

  /// The most from `most` down to `least` at which `fits`, which holds
  /// at less if at more; else `least`.
  static double _narrowed(
    double most,
    double least,
    bool Function(double) fits,
  ) {
    if (fits(most)) return most;
    if (!fits(least)) return least;
    var (lo, hi) = (least, most);
    for (var i = 0; i < 16; i++) {
      final mid = (lo + hi) / 2;
      if (fits(mid)) {
        lo = mid;
      } else {
        hi = mid;
      }
    }
    return lo;
  }
}
