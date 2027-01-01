// Notices of every length in the room a page leaves them, in the app's font.
// These tests live apart from the others because the font stays loaded.

import 'dart:async' show unawaited;
import 'dart:math' show max;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp, SessionGate;
import 'package:lexe_bot/route/credits.dart' show openCredits;
import 'package:lexe_bot/route/files.dart' show FilesPage, openFilesPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/credit_status.dart' show CreditStatus;
import 'package:lexe_bot/widget/notices.dart' show noticeSender;

import 'chat_notices_test.dart' show noticeRect, openChat;
import 'fixtures.dart' show TestStore;
import 'phone_width_test.dart' show paragraph, phone;
import 'settings_fixture.dart' show overviewSettings;

const sizes = [
  (size: Size(390, 844), top: 20.0, bottom: 0.0),
  (size: Size(390, 844), top: 47.0, bottom: 34.0),
  (size: Size(320, 568), top: 20.0, bottom: 0.0),
  (size: Size(320, 568), top: 47.0, bottom: 34.0),
];

enum Place { chats, chat, files, dialog }

/// A notice of `count` lines, each short enough to stay one line.
String linesOf(int count) =>
    [for (var line = 1; line <= count; line++) "Line $line"].join("\n");

/// Opens the app at `place` on a phone with text at `scale`.
Future<TestStore> open(
  WidgetTester tester,
  Place place, {
  required Size size,
  required double scale,
}) async {
  if (place == Place.chat) return openChat(tester, size: size, scale: scale);
  // Only a wide window opens a page as a dialog, which then stays one.
  final dialog = place == Place.dialog;
  await phone(tester, size: dialog ? const Size(1280, 820) : size);
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  final t = TestStore()
    ..signIn()
    ..apply(overviewSettings());
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pumpAndSettle();

  final context = tester.element(find.byType(SessionGate));
  switch (place) {
    case Place.files:
      unawaited(openFilesPage(context, t.store));
    case Place.dialog:
      unawaited(openCredits(context, t.store));
    case Place.chats || Place.chat:
  }
  await tester.pumpAndSettle();
  tester.view.physicalSize = size;
  await tester.pumpAndSettle();
  // Only the notice is under test, and a dialog's page was not made for a
  // window this small.
  if (dialog) tester.takeException();
  return t;
}

/// Sets the safe areas, and a keyboard `keyboard` points tall.
Future<void> inset(
  WidgetTester tester, {
  required double top,
  required double bottom,
  double keyboard = 0,
}) async {
  tester.view.viewPadding = FakeViewPadding(top: top, bottom: bottom);
  tester.view.padding = FakeViewPadding(
    top: top,
    bottom: max(0, bottom - keyboard),
  );
  tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
  await tester.pumpAndSettle();
}

Future<Rect> show(WidgetTester tester, TestStore t, String message) async {
  t.apply(
    rs.ErrorUpdate(
      error: rs.ErrorView(kind: rs.ErrorKind.other, message: message),
    ),
  );
  await tester.pumpAndSettle();
  return noticeRect(tester);
}

/// Where the last letter of `message` is drawn.
Rect lastLetter(WidgetTester tester, String message) {
  final shown = paragraph(tester, message);
  final box = shown
      .getBoxesForSelection(
        TextSelection(
          baseOffset: message.length - 1,
          extentOffset: message.length,
        ),
      )
      .single
      .toRect();
  return box.shift(shown.localToGlobal(Offset.zero));
}

void main() {
  for (final place in Place.values) {
    for (final (:size, :top, :bottom) in sizes) {
      for (final keyboard in const [0.0, 260.0, 328.0]) {
        final window =
            "${size.width.round()}x${size.height.round()}, insets "
            "${top.round()}/${bottom.round()}, keyboard ${keyboard.round()}";
        testWidgets("${place.name} keeps long notices on screen, $window", (
          tester,
        ) async {
          final t = await open(tester, place, size: size, scale: 3.12);
          await inset(tester, top: top, bottom: bottom, keyboard: keyboard);
          // A page with little room has faults of its own.
          if (place == Place.dialog) tester.takeException();

          for (final count in const [6, 12, 40]) {
            final message = linesOf(count);
            final bar = await show(tester, t, message);
            final why = "$count lines at $bar";
            expect(tester.takeException(), isNull, reason: why);
            expect(bar.top, greaterThanOrEqualTo(top), reason: why);
            final foot = size.height - max(bottom, keyboard);
            expect(bar.bottom, lessThanOrEqualTo(foot), reason: why);
            expect(bar.height, greaterThan(48.0), reason: why);

            // It covers the message box only once it fills the room over it.
            if (place == Place.chat) {
              final floor = tester.getRect(find.byType(CreditStatus)).top;
              expect(
                bar.bottom <= floor || bar.top <= top + 6,
                isTrue,
                reason: "$why over a floor at $floor",
              );
            }

            final node = tester.getSemantics(find.text(message));
            expect(node.label, message);
            expect(node.flagsCollection.isLiveRegion, isTrue);

            final words = find.descendant(
              of: find.byType(SnackBar),
              matching: find.byType(Scrollable),
            );
            if (words.evaluate().isNotEmpty) {
              final position = tester.state<ScrollableState>(words).position;
              while (position.extentAfter > 0) {
                final before = position.pixels;
                await tester.drag(words, const Offset(0, -60));
                await tester.pumpAndSettle();
                expect(position.pixels, greaterThan(before), reason: why);
              }
            }
            final last = lastLetter(tester, message);
            expect(last.top, greaterThanOrEqualTo(bar.top), reason: why);
            expect(last.bottom, lessThanOrEqualTo(bar.bottom), reason: why);

            ScaffoldMessenger.of(
              tester.element(find.byType(SnackBar)),
            ).removeCurrentSnackBar();
            await tester.pumpAndSettle();
          }
        });
      }
    }
  }

  // Where a short notice at the standard text was before long ones scrolled.
  const usual = {
    Place.chats: {
      (390, 0): [(15, 725, 375, 770), (15, 529, 375, 574)],
      (390, 34): [(15, 691, 375, 736), (15, 529, 375, 574)],
      (320, 0): [(15, 449, 305, 494), (15, 253, 305, 298)],
      (320, 34): [(15, 415, 305, 460), (15, 253, 305, 298)],
    },
    Place.chat: {
      (390, 0): [(15, 617, 375, 662), (15, 357, 375, 402)],
      (390, 34): [(15, 583, 375, 628), (15, 357, 375, 402)],
      (320, 0): [(15, 341, 305, 386), (15, 81, 305, 126)],
      (320, 34): [(15, 307, 305, 352), (15, 81, 305, 126)],
    },
    Place.files: {
      (390, 0): [(15, 789, 375, 834), (15, 529, 375, 574)],
      (390, 34): [(15, 755, 375, 800), (15, 529, 375, 574)],
      (320, 0): [(15, 513, 305, 558), (15, 253, 305, 298)],
      (320, 34): [(15, 479, 305, 524), (15, 253, 305, 298)],
    },
    Place.dialog: {
      (390, 0): [(55, 736, 335, 781), (55, 505, 335, 550)],
      (390, 34): [(55, 731, 335, 776), (55, 505, 335, 550)],
      (320, 0): [(55, 480, 265, 525), (55, 229, 265, 274)],
      (320, 34): [(55, 455, 265, 500), (55, 229, 265, 274)],
    },
  };
  for (final place in Place.values) {
    for (final (:size, :top, :bottom) in sizes) {
      testWidgets("${place.name} keeps a short notice where it was, "
          "${size.width.round()} wide over ${bottom.round()}", (tester) async {
        final t = await open(tester, place, size: size, scale: 1);
        final at = <(int, int, int, int)>[];
        for (final keyboard in const [0.0, 260.0]) {
          await inset(tester, top: top, bottom: bottom, keyboard: keyboard);
          if (place == Place.dialog) tester.takeException();
          final bar = await show(tester, t, "Couldn't reach the server.");
          at.add((
            bar.left.round(),
            bar.top.round(),
            bar.right.round(),
            bar.bottom.round(),
          ));
          expect(tester.takeException(), isNull);
          ScaffoldMessenger.of(
            tester.element(find.byType(SnackBar)),
          ).removeCurrentSnackBar();
          await tester.pumpAndSettle();
        }
        expect(at, usual[place]![(size.width.round(), bottom.round())]);
      });
    }
  }

  testWidgets("a long notice stays long enough to read", (tester) async {
    await open(tester, Place.chats, size: const Size(390, 844), scale: 1);
    final send = noticeSender(tester.element(find.byType(SessionGate)));
    // What the messenger reads, outside the bar that is drawn.
    final outer = find.byWidgetPredicate(
      (widget) => widget is SnackBar && widget.runtimeType != SnackBar,
    );
    Duration shown() => tester.widget<SnackBar>(outer).duration;
    send(const SnackBar(content: Text("Short")));
    await tester.pumpAndSettle();
    expect(shown(), const Duration(seconds: 4));
    send(SnackBar(content: Text("word " * 60)), replace: true);
    await tester.pumpAndSettle();
    expect(shown(), const Duration(seconds: 20));
  });

  testWidgets("a short notice with an action keeps it beside its words", (
    tester,
  ) async {
    await open(tester, Place.files, size: const Size(320, 568), scale: 3.12);
    await inset(tester, top: 20, bottom: 0);
    var undone = false;
    noticeSender(tester.element(find.byType(FilesPage)))(
      SnackBar(
        content: const Text("Moved a long name of a file to the Trash"),
        margin: const EdgeInsets.fromLTRB(24, 4, 24, 24),
        action: SnackBarAction(label: "Undo", onPressed: () => undone = true),
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(noticeRect(tester).top, greaterThanOrEqualTo(20.0));
    await tester.tap(find.text("Undo"));
    expect(undone, isTrue);
  });

  for (final size in const [Size(390, 844), Size(320, 568)]) {
    for (final scale in const [1.0, 3.12]) {
      testWidgets("the message box takes taps under a notice, "
          "${size.width.round()} at $scale", (tester) async {
        final t = await openChat(tester, size: size, scale: scale);
        await show(tester, t, "Try again.");
        final box = find.byType(EditableText);
        bool focused() =>
            tester.state<EditableTextState>(box).widget.focusNode.hasFocus;
        expect(focused(), isFalse);
        await tester.tap(box);
        await tester.pumpAndSettle();
        expect(focused(), isTrue);

        expect(find.byType(SnackBar), findsOne);
        final attach = find.byTooltip("Attach files");
        expect(attach.hitTestable(), findsOne);
        final routes = find.byType(ModalBarrier).evaluate().length;
        await tester.tap(attach);
        await tester.pumpAndSettle();
        expect(
          find.byType(ModalBarrier).evaluate().length,
          greaterThan(routes),
          reason: "the button opens its sheet",
        );
        expect(tester.takeException(), isNull);
      });
    }
  }

  testWidgets("only the bar itself keeps taps and drags from the page", (
    tester,
  ) async {
    await phone(tester, size: const Size(390, 844));
    var taps = 0;
    var undone = 0;
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => taps++,
            child: const SizedBox.expand(),
          ),
        ),
      ),
    );
    final send = noticeSender(
      tester.element(
        find.descendant(
          of: find.byType(Scaffold),
          matching: find.byType(GestureDetector),
        ),
      ),
    );

    for (final count in const [1, 60]) {
      send(
        SnackBar(
          content: Text(linesOf(count)),
          persist: true,
          action: SnackBarAction(label: "Undo", onPressed: () => undone++),
        ),
      );
      await tester.pumpAndSettle();
      final bar = noticeRect(tester);
      taps = 0;
      await tester.tapAt(Offset(bar.left / 2, bar.center.dy));
      await tester.tapAt(Offset(bar.center.dx, bar.bottom + 5));
      expect(taps, 2, reason: "$count lines: the margins");
      await tester.tapAt(Offset(bar.left + 6, bar.center.dy));
      expect(taps, 2, reason: "$count lines: the padding");

      await tester.dragFrom(
        Offset(bar.left + 6, bar.center.dy),
        Offset(0, bar.height),
      );
      await tester.pumpAndSettle();
      expect(find.byType(SnackBar), findsNothing);
    }

    send(
      SnackBar(
        content: const Text("Moved"),
        action: SnackBarAction(label: "Undo", onPressed: () => undone++),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text("Undo"));
    expect(undone, 1);
  });
}
