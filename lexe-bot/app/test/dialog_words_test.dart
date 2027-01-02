// The words of the app's dialogs, whole on a phone at the largest text, in
// the app's font. These tests live apart from the others because the font
// stays loaded.

import 'dart:math' as math;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show PrivacyLevelView;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/routines.dart' show Repeat;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/model_switch.dart' show ModelSwitchWarning;

import 'accessibility_dialogs_test.dart' show alerts;
import 'address_text_test.dart' show largest;
import 'connection_words_test.dart' show splitWords;
import 'fixtures.dart' show TestStore;
import 'phone_width_test.dart' show phone;

/// A phone's size, its safe areas and its keyboard's height.
typedef Screen = ({Size size, double top, double bottom, double keyboard});

const tall = (size: Size(390, 844), top: 47.0, bottom: 34.0, keyboard: 336.0);
const notched = (
  size: Size(320, 568),
  top: 47.0,
  bottom: 34.0,
  keyboard: 346.0,
);
const small = (size: Size(320, 568), top: 20.0, bottom: 0.0, keyboard: 260.0);
const screens = [tall, notched, small];

/// What a screen reader calls each field of each alert that has one, in
/// order: its label, or its example, or its text alone.
const names = {
  "remove Work laptop": ["Type the home's name to confirm"],
  "pair a computer": ["0000 0000"],
  "remove email": ["Password"],
  "delete account": ["Password"],
  "rename chat": [""],
  "new routine": [
    "Message to the agent\nSummarize what changed in my notes",
    "Name (optional)",
    "Time zone",
  ],
  "edit routine": ["Message to the agent", "Name (optional)", "Time zone"],
  "edit a routine in a chat": [
    "Message to the agent",
    "Name (optional)",
    "Time zone",
  ],
  "edit a routine in a chat still loading": [
    "Message to the agent",
    "Name (optional)",
    "Time zone",
  ],
  "edit a routine whose chat was deleted": [
    "Message to the agent",
    "Name (optional)",
    "Time zone",
    "Chat name (optional)\nThis routine's previous chat was deleted.",
  ],
  "edit a routine on a home with no chats": [
    "Message to the agent",
    "Name (optional)",
    "Time zone",
    "Chat name (optional)\nThis routine's previous chat was deleted.",
  ],
  "report reply": ["What was wrong (optional)"],
  "share feedback": ["Your feedback"],
  "rename file": [""],
};

/// Each example, by the alert and the field it is in.
const examples = {
  ("pair a computer", 0): "0000 0000",
  ("new routine", 0): "Summarize what changed in my notes",
  ("new routine", 1): "Notes summary",
  ("share feedback", 0):
      "Even if it worked, tell us what felt off or took too many steps.",
};

/// Names of a person's own, which may end in an ellipsis: a chat's title, and
/// the message that names a chat to make.
const ownNames = [
  "My reading list for the summer",
  "Sort my Downloads into folders",
];

/// Where each field and button is at standard text, by the dialog and the
/// screen's width: left, top, right and bottom. Only the dialogs that showed
/// a label or a word cut there are left out, as they have moved.
const standard = <(String, int), List<(double, double, double, double)>>{
  ("remove Work laptop", 390): [
    (64, 448, 326, 504),
    (138.1, 528, 208.6, 576),
    (216.6, 528, 326, 576),
  ],
  ("pair a computer", 390): [
    (64, 420, 326, 482),
    (151.5, 506, 222, 554),
    (230, 506, 326, 554),
  ],
  ("pair a computer", 320): [
    (64, 304.5, 256, 366.5),
    (81.5, 390.5, 152, 438.5),
    (160, 390.5, 256, 438.5),
  ],
  ("remove email", 390): [
    (64, 441, 326, 497),
    (93.1, 521, 163.6, 569),
    (171.6, 521, 326, 569),
  ],
  ("remove email", 320): [
    (64, 317, 256, 373),
    (185.5, 390, 256, 438),
    (101.6, 438, 256, 486),
  ],
  ("delete account", 390): [
    (64, 644, 326, 700),
    (84.3, 714, 154.8, 762),
    (162.8, 714, 326, 762),
  ],
  ("delete account", 320): [
    (64, 779, 256, 835),
    (185.5, 390, 256, 438),
    (92.8, 438, 256, 486),
  ],
  ("rename chat", 390): [
    (64, 387, 326, 443),
    (137.7, 467, 208.1, 511),
    (216.1, 467, 326, 511),
  ],
  ("rename chat", 320): [
    (64, 249, 256, 305),
    (67.7, 329, 138.1, 373),
    (146.1, 329, 256, 373),
  ],
  ("new routine", 390): [
    (64, 144, 326, 224),
    (64, 236, 326, 312),
    (64, 471, 326, 527),
    (64, 351, 195, 399),
    (195, 351, 326, 399),
    (64, 664, 195, 720),
    (195, 664, 326, 720),
    (110.6, 718, 181.1, 762),
    (189.1, 718, 326, 762),
  ],
  ("edit routine", 390): [
    (64, 144, 326, 224),
    (64, 236, 326, 312),
    (64, 579, 326, 635),
    (64, 351, 195, 399),
    (195, 351, 326, 399),
    (64, 772, 195, 828),
    (195, 772, 326, 828),
    (151.5, 718, 222, 762),
    (230, 718, 326, 762),
  ],
  ("report reply", 390): [
    (64, 413, 326, 517),
    (109.3, 541, 179.7, 589),
    (187.7, 541, 326, 589),
  ],
  ("share feedback", 390): [
    (64, 271, 326, 399),
    (84.4, 579, 154.8, 627),
    (162.8, 579, 326, 627),
  ],
  ("share feedback", 320): [
    (64, 136, 256, 264),
    (185.5, 390, 256, 438),
    (92.8, 438, 256, 486),
  ],
  ("rename file", 390): [
    (64, 385, 326, 441),
    (137.7, 465, 208.1, 513),
    (216.1, 465, 326, 513),
  ],
  ("rename file", 320): [
    (64, 259.5, 256, 315.5),
    (67.7, 339.5, 138.1, 387.5),
    (146.1, 339.5, 256, 387.5),
  ],
};

final dialog = find.byType(AlertDialog).last;
Finder inDialog(Type type) => find.descendant(
  of: dialog,
  matching: find.byWidgetPredicate((widget) => widget.runtimeType == type),
);
final fields = inDialog(TextField);

/// Raises the keyboard to `inset`, over the bottom safe area.
void raise(WidgetTester tester, Screen screen, double inset) {
  tester.view.viewInsets = FakeViewPadding(bottom: inset);
  tester.view.viewPadding = FakeViewPadding(
    top: screen.top,
    bottom: screen.bottom,
  );
  tester.view.padding = FakeViewPadding(
    top: screen.top,
    bottom: inset > 0 ? 0 : screen.bottom,
  );
}

/// Opens the alert `name` on `screen`, then sets the text to `scale`.
Future<void> show(
  WidgetTester tester,
  String name,
  Screen screen,
  double scale,
) async {
  await phone(tester, size: screen.size);
  raise(tester, screen, 0);
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  final open = alerts.singleWhere((alert) => alert.$1 == name).$2;
  await open(tester, TestStore()..signIn());
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  await tester.pumpAndSettle();
  expect(dialog, findsOne);
}

/// Focuses field `i` and raises the keyboard under it.
Future<void> type(WidgetTester tester, int i, Screen screen) async {
  await tester.ensureVisible(fields.at(i));
  await tester.pumpAndSettle();
  await tester.showKeyboard(fields.at(i));
  raise(tester, screen, screen.keyboard);
  await tester.pumpAndSettle();
}

/// The texts in `part` that show cut: those that need more height than they
/// have, set free of their own limits.
List<String> cutTexts(WidgetTester tester, Finder part) {
  final shown = find.descendant(of: part, matching: find.byType(RichText));
  return [
    for (final paragraph in tester.renderObjectList<RenderParagraph>(shown))
      if (_cut(paragraph)) paragraph.text.toPlainText(),
  ];
}

bool _cut(RenderParagraph paragraph) {
  final painter = TextPainter(
    text: paragraph.text,
    textDirection: paragraph.textDirection,
    textScaler: paragraph.textScaler,
    locale: paragraph.locale,
  )..layout(maxWidth: paragraph.constraints.maxWidth);
  final height = painter.height;
  painter.dispose();
  return height > paragraph.size.height + 0.5;
}

/// Checks that the texts of `part` are whole, but for an address too long for
/// a line and the `ownNames`.
void checkWords(WidgetTester tester, Finder part, String state) {
  expect(tester.takeException(), isNull, reason: state);
  final cut = cutTexts(tester, part).where((text) => !ownNames.contains(text));
  expect(cut, isEmpty, reason: "cut, $state");
  final split = splitWords(
    tester,
    part,
  ).where((line) => !line.replaceAll("|", "").contains("@example.com"));
  expect(split, isEmpty, reason: "split, $state");
}

/// Checks that the labels of the buttons in `part` are whole, and keep their
/// room above and below.
void checkButtons(WidgetTester tester, Finder part) {
  var checked = 0;
  for (final (type, room) in [
    (FilledButton, 14.0),
    (OutlinedButton, 14.0),
    (TextButton, 13.0),
  ]) {
    final buttons = find.descendant(
      of: part,
      matching: find.byElementPredicate(
        (element) =>
            element.widget.runtimeType == type &&
            element.findAncestorWidgetOfExactType<SegmentedButton<bool>>() ==
                null,
      ),
    );
    for (var i = 0; i < buttons.evaluate().length; i++) {
      final button = buttons.at(i);
      final label = find.descendant(
        of: button,
        matching: find.byType(RichText),
      );
      // An icon beside the label, as Copy's, comes with its own padding.
      if (label.evaluate().length != 1) continue;
      final text = tester.renderObject<RenderParagraph>(label).text;
      final reason = text.toPlainText();
      expect(splitWords(tester, button), isEmpty, reason: reason);
      // The button as it is drawn, without the margin of its tap target.
      final drawn = tester.getRect(
        find.descendant(of: button, matching: find.byType(Material)),
      );
      final words = tester.getRect(label);
      expect(
        words.top - drawn.top,
        greaterThanOrEqualTo(room - 0.1),
        reason: reason,
      );
      expect(
        drawn.bottom - words.bottom,
        greaterThanOrEqualTo(room - 0.1),
        reason: reason,
      );
      checked++;
    }
  }
  expect(checked, isPositive);
}

/// What a screen reader calls `field`.
String nameOf(WidgetTester tester, Finder field) => tester
    .getSemantics(
      find.descendant(of: field, matching: find.byType(EditableText)),
    )
    .label;

/// A larger text at which the alerts keep their standard layout.
const middling = 1.65;

/// Runs `test` on each screen, at standard, middling and the largest text.
void everywhere(
  String what,
  Future<void> Function(WidgetTester tester, Screen screen, double scale) test,
) {
  for (final screen in screens) {
    for (final scale in [1.0, middling, largest]) {
      testWidgets(
        "$what, ${screen.size.width.round()} points wide with a "
        "${screen.keyboard.round()} point keyboard at $scale×",
        (tester) => test(tester, screen, scale),
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }
  }
}

void main() {
  for (final MapEntry(key: name, value: labels) in names.entries) {
    everywhere("$name shows its labels whole", (tester, screen, scale) async {
      await show(tester, name, screen, scale);
      // Only the labels are checked here, whatever else the dialog does.
      tester.takeException();
      expect(fields, findsNWidgets(labels.length));
      final shown = [for (final label in labels) label.split("\n").first];
      bool isLabel(String text) => shown.contains(text) && text != "0000 0000";

      for (final (i, label) in labels.indexed) {
        expect(cutTexts(tester, dialog).where(isLabel), isEmpty);
        expect(nameOf(tester, fields.at(i)), label);
        await type(tester, i, screen);
        tester.takeException();
        expect(cutTexts(tester, dialog).where(isLabel), isEmpty);
        // An example goes by its own name only while it shows.
        expect(nameOf(tester, fields.at(i)), startsWith(shown[i]));
        expect(
          FocusManager.instance.primaryFocus?.context
              ?.findAncestorWidgetOfExactType<EditableText>(),
          isNotNull,
          reason: "the field keeps its focus",
        );
      }
    });
  }

  for (final MapEntry(key: (name, i), value: example) in examples.entries) {
    everywhere("$name shows ${example.split(" ").first}… whole", (
      tester,
      screen,
      scale,
    ) async {
      await show(tester, name, screen, scale);
      tester.takeException();
      for (final keyboard in [false, true]) {
        if (keyboard) await type(tester, i, screen);
        tester.takeException();
        final state = keyboard ? "keyboard up" : "opened";
        expect(
          cutTexts(tester, fields.at(i)).where((text) => text == example),
          isEmpty,
          reason: state,
        );
        expect(splitWords(tester, fields.at(i)), isEmpty, reason: state);
        final drawn = tester.renderObject<RenderParagraph>(
          find.descendant(
            of: find.descendant(of: fields.at(i), matching: find.text(example)),
            matching: find.byType(RichText),
          ),
        );
        expect(
          drawn.textScaler.scale(16),
          greaterThanOrEqualTo(math.max(16, 16 * scale * 0.5)),
          reason: "no smaller than it needs to be",
        );
      }
    });
  }

  for (final repeat in [null, ...Repeat.values]) {
    final when = repeat?.label ?? "once";
    everywhere("a routine run $when keeps its words whole", (
      tester,
      screen,
      scale,
    ) async {
      await show(tester, "new routine", screen, scale);
      tester.takeException();
      if (repeat == null) {
        final once = find.text("Once");
        await tester.ensureVisible(once);
        await tester.pumpAndSettle();
        await tester.tap(once);
      } else {
        final menu = find.byType(DropdownButton<Repeat>);
        tester.widget<DropdownButton<Repeat>>(menu).onChanged!(repeat);
      }
      await tester.pumpAndSettle();
      checkWords(tester, find.byType(Column), when);
    });
  }

  // A new routine has no menu of chats yet, and an edit's menu of homes is
  // disabled.
  for (final (name, opening) in [
    ("new routine", [0, 1]),
    ("edit a routine in a chat", [0, 2]),
  ]) {
    everywhere("the menus of $name keep their words whole", (
      tester,
      screen,
      scale,
    ) async {
      await show(tester, name, screen, scale);
      final menus = find.byWidgetPredicate(
        (widget) => widget is DropdownButton,
      );
      expect(menus, findsNWidgets(opening.last + 1));
      for (final i in opening) {
        await tester.ensureVisible(menus.at(i));
        await tester.pumpAndSettle();
        await tester.tap(menus.at(i));
        await tester.pumpAndSettle();
        final items = find.byWidgetPredicate(
          (widget) => "${widget.runtimeType}".startsWith("_DropdownMenu<"),
        );
        expect(items, findsOne);
        // A chat's own title may end in an ellipsis.
        expect(splitWords(tester, items), isEmpty, reason: "menu $i");
        expect(tester.takeException(), isNull, reason: "menu $i");
        Navigator.of(tester.element(items)).pop();
        await tester.pumpAndSettle();
      }
    });
  }

  everywhere("the ends of where a routine posts leave its words whole", (
    tester,
    screen,
    scale,
  ) async {
    await show(tester, "edit a routine in a chat", screen, scale);
    tester.takeException();
    final words = find.textContaining("each\u00a0time");
    await tester.ensureVisible(words.first);
    await tester.pumpAndSettle();
    final control = find.ancestor(
      of: words.first,
      matching: find.byType(SegmentedButton<bool>),
    );
    final style = tester.widget<SegmentedButton<bool>>(control).style!;
    final drawn = tester
        .getRect(
          find.ancestor(of: words.first, matching: find.byType(TextButton)),
        )
        .expandToInclude(
          tester.getRect(
            find.ancestor(of: words.last, matching: find.byType(TextButton)),
          ),
        );
    final outline = style.shape!.resolve({})!.getOuterPath(drawn);
    for (final paragraph in tester.renderObjectList<RenderParagraph>(
      find.descendant(of: control, matching: find.byType(RichText)),
    )) {
      final origin = paragraph.localToGlobal(Offset.zero);
      final lines = paragraph.getBoxesForSelection(
        TextSelection(
          baseOffset: 0,
          extentOffset: paragraph.text.toPlainText().length,
        ),
      );
      for (final line in lines) {
        final box = line.toRect().shift(origin);
        // A line's letters leave about a fifth of it free above and below.
        final ink = Rect.fromLTRB(
          box.left,
          box.top + box.height / 5,
          box.right,
          box.bottom - box.height / 5,
        );
        for (final corner in [
          ink.topLeft,
          ink.topRight,
          ink.bottomLeft,
          ink.bottomRight,
        ]) {
          expect(outline.contains(corner), isTrue, reason: "$box in $drawn");
        }
      }
    }
  });

  everywhere("the routine form's switch stands where its words fit", (
    tester,
    screen,
    scale,
  ) async {
    await show(tester, "new routine", screen, scale);
    tester.takeException();
    final title = find.text("Skip approvals for this routine");
    final toggle = find.byType(Switch);
    await tester.ensureVisible(title);
    await tester.pumpAndSettle();

    final words = tester.getRect(title);
    final below = screen.size.width == 320 && scale == largest;
    expect(splitWords(tester, title), isEmpty);
    expect(
      tester.getRect(toggle),
      below
          ? isA<Rect>()
                .having((at) => at.top, "top", greaterThan(words.bottom))
                .having((at) => at.left, "left", closeTo(words.left, 1))
          : isA<Rect>().having(
              (at) => at.left,
              "left",
              greaterThanOrEqualTo(words.right),
            ),
    );

    // The row is one control, which its words work too.
    expect(
      tester.getSemantics(title).label,
      startsWith("Skip approvals for this routine"),
    );
    expect(
      tester.getSemantics(title),
      isSemantics(hasToggledState: true, isToggled: false, hasTapAction: true),
    );
    await tester.tap(title);
    await tester.pumpAndSettle();
    expect(tester.widget<Switch>(toggle).value, isTrue);
  });

  for (final (name, _, _) in alerts) {
    everywhere("$name keeps its buttons' words whole, with room", (
      tester,
      screen,
      scale,
    ) async {
      await show(tester, name, screen, scale);
      tester.takeException();
      checkButtons(tester, dialog);
    });
  }

  everywhere("switch model keeps its words whole, with room", (
    tester,
    screen,
    scale,
  ) async {
    await phone(tester, size: screen.size);
    raise(tester, screen, 0);
    tester.platformDispatcher.textScaleFactorTestValue = scale;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: const ModelSwitchWarning(
          name: "A model with a long name",
          level: PrivacyLevelView.unchecked,
          sharedMemory: true,
        ),
      ),
    );
    checkButtons(tester, find.byType(ModelSwitchWarning));
    checkWords(tester, find.byType(ModelSwitchWarning), "opened");
  });

  for (final (name, _, hasField) in alerts) {
    everywhere("$name keeps its words whole", (tester, screen, scale) async {
      await show(tester, name, screen, scale);
      checkWords(tester, dialog, "opened");
      if (!hasField) return;

      // Too little room for this dialog's field, which is left as it is.
      if (name == "rename chat" && screen == notched) return;
      for (var i = 0; i < names[name]!.length; i++) {
        await type(tester, i, screen);
        checkWords(tester, dialog, "keyboard up in field $i");
        raise(tester, screen, 0);
        await tester.pumpAndSettle();
        checkWords(tester, dialog, "keyboard down from field $i");
      }
    });
  }

  for (final name in names.keys) {
    everywhere("$name holds as the keyboard moves", (
      tester,
      screen,
      scale,
    ) async {
      await show(tester, name, screen, scale);
      tester.takeException();
      // The keyboard's height changes frame by frame, and the dialog follows
      // it with an animation of its own.
      for (final to in const [
        [0.2, 0.4, 0.6, 0.8, 1.0],
        [0.8, 0.6, 0.4, 0.2, 0.0],
      ]) {
        await tester.showKeyboard(fields.last);
        for (final part in to) {
          raise(tester, screen, screen.keyboard * part);
          await tester.pump(const Duration(milliseconds: 16));
          expect(tester.takeException(), isNull, reason: "at $part");
        }
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull, reason: "at ${to.last}, still");
      }
    });
  }

  for (final MapEntry(key: (name, width), value: places) in standard.entries) {
    testWidgets(
      "$name at standard text stays where it was, $width points",
      (tester) async {
        await show(tester, name, width == 390 ? tall : notched, 1);
        tester.takeException();
        final controls = [
          for (final type in [TextField, TextButton, FilledButton])
            ...inDialog(type).evaluate(),
        ];
        expect(controls, hasLength(places.length));
        for (final (i, (left, top, right, bottom)) in places.indexed) {
          final at = tester.getRect(
            find.byElementPredicate((element) => element == controls[i]),
          );
          expect(
            at,
            rectMoreOrLessEquals(
              Rect.fromLTRB(left, top, right, bottom),
              epsilon: 0.1,
            ),
            reason: "${controls[i].widget.runtimeType} $i",
          );
        }
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );
  }
}
