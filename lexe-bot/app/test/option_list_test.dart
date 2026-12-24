// A setting's options, in a box: how each row is drawn, and that they are one
// radio group to the keyboard and to a screen reader.

import 'dart:ui' show PointerDeviceKind, SemanticsRole;

import 'package:flutter/gestures.dart' show kPressTimeout;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxPalette, LxRadius, LxTheme;
import 'package:lexe_bot/widget/components.dart' show OptionList;

const List<(int, String)> options = [(1, "One"), (2, "Two"), (3, "Three")];

/// The options, the second chosen, between two buttons, in a window `width`
/// wide. A pick goes to `picks`, and is taken unless `refuses`.
Future<List<int>> pumpOptions(
  WidgetTester tester, {
  ThemeData? theme,
  double width = 1280,
  bool refuses = false,
}) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = Size(width, 800);
  addTearDown(tester.view.reset);
  final picks = <int>[];
  var chosen = 2;
  await tester.pumpWidget(
    MaterialApp(
      theme: theme ?? LxTheme.light(),
      home: Material(
        child: StatefulBuilder(
          builder: (context, setState) => Column(
            children: [
              TextButton(onPressed: () {}, child: const Text("Before")),
              OptionList(
                options: options,
                value: chosen,
                onPick: (option) {
                  picks.add(option);
                  if (!refuses) setState(() => chosen = option);
                },
                hints: const ["What they do"],
              ),
              TextButton(onPressed: () {}, child: const Text("After")),
            ],
          ),
        ),
      ),
    ),
  );
  return picks;
}

/// The row that says `label`.
Finder row(String label) => find.widgetWithText(RawRadio<int>, label);

Container drawn(WidgetTester tester, String label) => tester.widget<Container>(
  find.descendant(of: row(label), matching: find.byType(Container)),
);

Color? fill(WidgetTester tester, String label) =>
    (drawn(tester, label).decoration! as BoxDecoration).color;

/// Whether the row that says `label` has the ring of the keyboard's focus.
bool ringed(WidgetTester tester, String label) =>
    drawn(tester, label).foregroundDecoration != null;

/// The options whose check shows.
List<String> checked(WidgetTester tester) => [
  for (final (_, label) in options)
    if (tester
        .widget<Visibility>(
          find.descendant(of: row(label), matching: find.byType(Visibility)),
        )
        .visible)
      label,
];

bool focused(WidgetTester tester, String label) =>
    Focus.of(tester.element(find.text(label))).hasPrimaryFocus;

Future<void> press(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyEvent(key);
  await tester.pump();
}

void main() {
  for (final (name, theme, p) in [
    ("light", LxTheme.light(), LxPalette.light),
    ("dark", LxTheme.dark(), LxPalette.dark),
  ]) {
    testWidgets("$name: the chosen row's fill stands out most from the words, "
        "with its check, and the others recede, less so under a pointer", (
      tester,
    ) async {
      await pumpOptions(tester, theme: theme);
      Color? words(String label) =>
          tester.widget<Text>(find.text(label)).style!.color;
      expect(checked(tester), ["Two"]);
      expect(
        [for (final (_, label) in options) fill(tester, label)],
        [p.option, p.optionChosen, p.option],
      );
      double fromWords(Color fill) =>
          (fill.computeLuminance() - p.foreground.computeLuminance()).abs();
      expect(fromWords(p.optionChosen), greaterThan(fromWords(p.option)));
      expect(
        [for (final (_, label) in options) words(label)],
        [p.fgOption, p.foreground, p.fgOption],
      );

      // As on a desktop, which has no touch to turn hover off.
      final focus = FocusManager.instance;
      focus.highlightStrategy = FocusHighlightStrategy.alwaysTraditional;
      addTearDown(
        () => focus.highlightStrategy = FocusHighlightStrategy.automatic,
      );
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      await mouse.moveTo(tester.getCenter(row("One")));
      await tester.pump();
      expect(fill(tester, "One"), p.optionHover);
      await mouse.moveTo(tester.getCenter(row("Two")));
      await tester.pump();
      expect(fill(tester, "One"), p.option);
      expect(fill(tester, "Two"), p.optionChosen);

      final lines = tester.widgetList<Divider>(find.byType(Divider));
      expect(
        [for (final line in lines) line.color],
        [p.optionLine, p.optionLine],
      );
    });
  }

  testWidgets("a row held down shows it before it is picked", (tester) async {
    final picks = await pumpOptions(tester);
    final press = await tester.startGesture(tester.getCenter(row("One")));
    // Past the time in which a touch may still turn out to be a scroll.
    await tester.pump(kPressTimeout);
    expect(fill(tester, "One"), LxPalette.light.optionHover);
    expect(picks, isEmpty);
    await press.cancel();
    await tester.pump();
    expect(fill(tester, "One"), LxPalette.light.option);
    expect(picks, isEmpty);
  });

  for (final (platform, width, height) in [
    (TargetPlatform.macOS, 1280.0, 40.0),
    (TargetPlatform.macOS, 390.0, 44.0),
    (TargetPlatform.iOS, 1280.0, 44.0),
  ]) {
    testWidgets(
      "at $width wide, a row is $height tall, with a line between "
      "two, inside the outline",
      variant: TargetPlatformVariant.only(platform),
      (tester) async {
        await pumpOptions(tester, width: width);
        final rows = [
          for (final (_, label) in options) tester.getRect(row(label)),
        ];
        expect([for (final row in rows) row.height], everyElement(height));
        expect(rows[1].top - rows[0].bottom, 1);
        expect(rows[2].top - rows[1].bottom, 1);
        final box = tester.getRect(find.byType(RadioGroup<int>));
        expect(box, rows.first.expandToInclude(rows.last).inflate(1));
        expect(tester.getTopLeft(find.text("One")).dx - rows[0].left, 16);
        expect(
          (drawn(tester, "One").decoration! as BoxDecoration).borderRadius,
          const BorderRadius.vertical(top: Radius.circular(LxRadius.r300 - 1)),
        );
      },
    );
  }

  testWidgets("a tap anywhere on a row picks it, and a refused pick leaves "
      "the row chosen as it was", (tester) async {
    var picks = await pumpOptions(tester);
    await tester.tapAt(
      tester.getRect(row("Three")).centerRight - const Offset(4, 0),
    );
    await tester.pump();
    expect(picks, [3]);
    expect(checked(tester), ["Three"]);

    await tester.pumpWidget(const SizedBox.shrink());
    picks = await pumpOptions(tester, refuses: true);
    await tester.tap(row("Three"));
    await tester.pump();
    expect(picks, [3]);
    expect(checked(tester), ["Two"]);
    expect(fill(tester, "Three"), LxPalette.light.option);
  });

  testWidgets("the keyboard stops at the chosen row alone, which has a ring, "
      "and the arrows move the choice and the focus, around the ends", (
    tester,
  ) async {
    final picks = await pumpOptions(tester);
    await press(tester, LogicalKeyboardKey.tab);
    expect(focused(tester, "Before"), isTrue);
    expect([
      for (final (_, l) in options) ringed(tester, l),
    ], everyElement(false));
    await press(tester, LogicalKeyboardKey.tab);
    expect(focused(tester, "Two"), isTrue);
    expect(ringed(tester, "Two"), isTrue);
    expect(picks, isEmpty);
    await press(tester, LogicalKeyboardKey.tab);
    expect(focused(tester, "After"), isTrue);
    expect(ringed(tester, "Two"), isFalse);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.shift);
    await press(tester, LogicalKeyboardKey.tab);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shift);
    expect(focused(tester, "Two"), isTrue);
    for (final (key, label) in [
      (LogicalKeyboardKey.arrowDown, "Three"),
      (LogicalKeyboardKey.arrowDown, "One"),
      (LogicalKeyboardKey.arrowUp, "Three"),
    ]) {
      await press(tester, key);
      expect(checked(tester), [label]);
      expect(focused(tester, label), isTrue);
      expect(ringed(tester, label), isTrue);
    }
    expect(picks, [3, 1, 3]);
  });

  testWidgets("an arrow scrolls the row it moves to into view, as far as "
      "needed, and neither a tap nor focus that comes back scrolls", (
    tester,
  ) async {
    var chosen = 0;
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Material(
          child: Align(
            alignment: Alignment.topLeft,
            child: SizedBox(
              height: 180,
              child: SingleChildScrollView(
                controller: scroll,
                child: StatefulBuilder(
                  builder: (context, setState) => OptionList(
                    options: [for (var i = 0; i < 8; i++) (i, "Row $i")],
                    value: chosen,
                    onPick: (option) => setState(() => chosen = option),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final view = tester.getRect(find.byType(SingleChildScrollView));
    bool whole(String label) {
      final rect = tester.getRect(row(label));
      return rect.top >= view.top && rect.bottom <= view.bottom;
    }

    // The fourth row is cut by the view's end.
    expect(whole("Row 2"), isTrue);
    expect(whole("Row 3"), isFalse);
    await tester.tapAt(tester.getTopLeft(row("Row 3")) + const Offset(20, 4));
    await tester.pumpAndSettle();
    expect(chosen, 3);
    expect(scroll.offset, 0);
    Focus.of(tester.element(find.text("Row 3"))).requestFocus();
    await tester.pumpAndSettle();
    expect(focused(tester, "Row 3"), isTrue);
    expect(scroll.offset, 0);

    // Down: each row in turn just reaches the view's end.
    for (final label in ["Row 4", "Row 5", "Row 6", "Row 7"]) {
      await press(tester, LogicalKeyboardKey.arrowDown);
      expect(focused(tester, label), isTrue);
      expect(tester.getRect(row(label)).bottom, moreOrLessEquals(view.bottom));
    }

    // Up: nothing moves while the row is whole in view, then each just
    // reaches the view's start.
    final low = scroll.offset;
    var still = 0;
    for (final label in ["Row 6", "Row 5", "Row 4", "Row 3", "Row 2"]) {
      final shown = whole(label);
      final before = scroll.offset;
      await press(tester, LogicalKeyboardKey.arrowUp);
      expect(focused(tester, label), isTrue);
      expect(whole(label), isTrue);
      if (shown) {
        still++;
        expect(scroll.offset, before);
      } else {
        expect(tester.getRect(row(label)).top, moreOrLessEquals(view.top));
      }
    }
    expect(still, greaterThan(0));
    expect(scroll.offset, lessThan(low));
  });

  testWidgets("a screen reader hears one group, each row by its words, and "
      "which one is chosen, and can pick another", (tester) async {
    final semantics = tester.ensureSemantics();
    final picks = await pumpOptions(tester);
    void expectChosen(int chosen) {
      for (final (option, label) in options) {
        expect(
          tester.getSemantics(row(label)),
          isSemantics(
            label: label,
            isInMutuallyExclusiveGroup: true,
            hasCheckedState: true,
            isChecked: option == chosen,
            isEnabled: true,
            isFocusable: true,
            hasTapAction: true,
          ),
        );
      }
    }

    expect(
      find.semantics.byPredicate(
        (node) => node.getSemanticsData().role == SemanticsRole.radioGroup,
      ),
      findsOne,
    );
    expectChosen(2);
    tester.semantics.tap(find.semantics.byLabel("One"));
    await tester.pump();
    expect(picks, [1]);
    expectChosen(1);
    semantics.dispose();
  });
}
