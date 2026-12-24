// Which subsection of a page of Settings its navbar marks, by how far the
// page is scrolled.

import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/sections.dart' show PageScroll, Pin, inView, keepPin;

void main() {
  group("the subsection in view", () {
    /// A view 800 px high, scrolled `scrolled` down `content` px of content.
    PageScroll view(double scrolled, [double content = 5000]) =>
        (scrolled: scrolled, height: 800, content: content);

    test("is the first at the top, over those that begin close under it", () {
      expect(inView([24, 76, 180], view(0)), 0);
      expect(inView([72, 320, 900], view(0)), 0);
      expect(inView([300, 600], view(0)), 0);
    });

    test("is the first to begin in the view's first quarter", () {
      expect(inView([-400, 200, 600], view(1000)), 1);
      expect(inView([-10, 60, 150], view(1000)), 1);
    });

    test("is the last above the view while none begins in that quarter", () {
      expect(inView([-400, 201, 600], view(1000)), 0);
    });

    test("is one that a click left a fraction above the top", () {
      expect(inView([-0.4, 52, 180], view(1000)), 0);
    });

    test("is each of the last in turn, the last at the end", () {
      expect(inView([-500, 500, 900], view(3800)), 1);
      expect(inView([-700, 300, 700], view(4000)), 2);
      expect(inView([-900, 100, 500], view(4200)), 2);
    });

    test("goes from the first to the last on a page that scrolls a little", () {
      expect(inView([72, 400, 700], view(0, 900)), 0);
      expect(inView([-28, 300, 600], view(100, 900)), 2);
    });
  });

  group("a subsection the user went to", () {
    const ids = ["0", "1", "2", "3", "4"];
    Pin went(int row, {double nearest = double.infinity, String? rest}) =>
        (id: ids[row], scrolled: 4200, nearest: nearest, rest: rest);

    /// The pin at row 2, as the view goes to each of `stops` in turn.
    Pin? along(List<double> stops) => stops.fold(
      went(2),
      (pin, scrolled) => pin == null
          ? null
          : keepPin(pin, scrolled: scrolled, seen: 4, ids: ids),
    );

    /// Whether a pin at `row`, there with `rest` in view, holds with `seen`,
    /// `off` from there, up and down alike.
    bool holds(int row, int rest, int seen, [double off = 25]) {
      final there = went(row, nearest: 0, rest: ids[rest]);
      final kept = {
        for (final by in [-off, off])
          keepPin(there, scrolled: 4200 + by, seen: seen, ids: ids),
      };
      expect(kept, hasLength(1));
      expect(kept.single, anyOf(there, isNull));
      return kept.single != null;
    }

    test("stays on the way there, and notes how near it has been", () {
      expect(along([2000]), went(2, nearest: 2200));
      expect(along([2000, 4150]), went(2, nearest: 50));
    });

    test("stays through a small scroll back on the way", () {
      expect(along([2000, 1976]), went(2, nearest: 2200));
      expect(along([2000, 1976, 4200])?.rest, "4");
    });

    test("goes once the page is taken back on the way, or past there", () {
      expect(along([2000, 1975]), isNull);
      // From the nearest it was, by however many scrolls.
      expect(along([2000, 1990, 1980, 1975]), isNull);
      expect(along([4190, 4234]), isNotNull);
      expect(along([4190, 4235]), isNull);
    });

    test("is there within a pixel, and notes what is in view then", () {
      for (final scrolled in [4199.0, 4200.0, 4201.0]) {
        expect(along([2000, scrolled])?.rest, "4");
      }
      for (final scrolled in [4198.0, 4202.0]) {
        expect(along([2000, scrolled]), went(2, nearest: 2));
      }
    });

    test("holds through a small scroll, whatever is in view", () {
      for (var seen = 0; seen < 5; seen++) {
        expect(holds(2, 4, seen, 24), isTrue);
        expect(holds(2, 2, seen, 24), isTrue);
      }
    });

    test("goes past a small scroll if it was itself in view there", () {
      for (final seen in [1, 2, 3]) {
        expect(holds(2, 2, seen), isFalse);
      }
    });

    test("holds until what is in view, from below or above, reaches it", () {
      expect(
        [
          for (final seen in [4, 3, 2, 1]) holds(2, 4, seen),
        ],
        [true, true, false, false],
      );
      expect(
        [
          for (final seen in [0, 1, 2, 3, 4]) holds(3, 1, seen),
        ],
        [false, true, true, false, false],
      );
    });

    test("goes once what is in view is farther from it than it was", () {
      expect(holds(1, 3, 4), isFalse);
    });

    test("holds as a subsection comes between it and what was in view", () {
      final there = went(1, nearest: 0, rest: "3");
      final without = [...ids]..remove("2");
      expect(keepPin(there, scrolled: 4175, seen: 2, ids: without), there);
      expect(keepPin(there, scrolled: 4175, seen: 3, ids: ids), there);
    });
  });
}
