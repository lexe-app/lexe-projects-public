// A chat's title whole on a phone, in the app's font. These tests live apart
// from the others because the font stays loaded.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatHeader;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;

import 'fixtures.dart' show TestStore;
import 'phone_width_test.dart' show paragraph, phone;

/// The words of `title` that take more than one line.
List<String> splitWords(RenderParagraph title) => [
  for (final word in RegExp(r"\S+").allMatches(title.text.toPlainText()))
    if (title
            .getBoxesForSelection(
              TextSelection(baseOffset: word.start, extentOffset: word.end),
            )
            .map((box) => box.top.round())
            .toSet()
            .length >
        1)
      word.group(0)!,
];

Future<RenderParagraph> showTitle(
  WidgetTester tester,
  String title, {
  required double width,
  required double scale,
}) async {
  await phone(tester, size: Size(width, 640));
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  final t = TestStore()..signIn();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: ChatHeader(
          store: t.store,
          chat: rs.ChatView(
            id: "chat",
            home: "cloud",
            title: title,
            level: rs.PrivacyLevelView.tee,
            run: rs.RunView.idle,
            modelQuiet: false,
            pending: false,
            held: true,
            browser: false,
          ),
          leading: IconButton(onPressed: () {}, icon: Icon(LxIcons.back)),
        ),
      ),
    ),
  );
  expect(tester.takeException(), isNull);
  return paragraph(tester, title);
}

void main() {
  const long = "Pneumonoultramicroscopicsilico"; // 30 letters.
  const sentence =
      "Compare the Saturday morning trains between Lisbon and Porto for "
      "the whole family";

  for (final width in const [320.0, 390.0]) {
    for (final scale in const [1.0, 3.12]) {
      for (final title in const ["Saturday plans", long, sentence]) {
        testWidgets("${title.split(" ").first} at $width and $scale", (
          tester,
        ) async {
          final shown = await showTitle(
            tester,
            title,
            width: width,
            scale: scale,
          );
          expect(splitWords(shown), isEmpty);
          expect(shown.didExceedMaxLines, title != "Saturday plans");
          final size = shown.textScaler.scale(1);
          expect(size, inInclusiveRange(1.0, 1.5));
          // Only a word too wide for the line draws a title smaller.
          if (title == sentence && width == 390) {
            expect(size, scale.clamp(1.0, 1.5));
          }
          // And no smaller than the word needs.
          if (title != long && scale > 1) expect(size, greaterThan(1.3));
          // The one long word ends in its ellipsis on a single line.
          if (title == long) {
            expect(shown.maxLines, 1);
            expect(size, 1.0);
          }
        });
      }
    }
  }

  testWidgets("the lock keeps its tap target beside a fitted title", (
    tester,
  ) async {
    await showTitle(tester, "Saturday plans", width: 320, scale: 3.12);
    final lock = find.byWidgetPredicate(
      (widget) =>
          widget is IconButton &&
          (widget.tooltip?.startsWith("Who can read") ?? false),
    );
    final target = tester.getSize(lock);
    expect(target.width, greaterThanOrEqualTo(44.0));
    expect(target.height, greaterThanOrEqualTo(44.0));
  });
}
