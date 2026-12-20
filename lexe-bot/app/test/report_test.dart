// "Report reply": where a reply offers it, and the dialog it opens, which
// sends the reply's report from the app.

import 'dart:async' show Completer;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show ErrorKind, ErrorView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/report.dart' show report;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show MessageSelection;
import 'package:lexe_bot/widget/components.dart' show Spinner;

import 'fixtures.dart';

/// A chat with a reply, whose report dialog is open.
Future<TestStore> openReport(WidgetTester tester) async {
  final t = TestStore()..signIn();
  t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(body: ChatPane(store: t.store)),
    ),
  );
  await tester.tap(find.byTooltip("More for this reply"));
  await tester.pumpAndSettle();
  await tester.tap(find.text("Report reply"));
  await tester.pumpAndSettle();
  return t;
}

/// The dialog's "Send report".
FilledButton sendButton(WidgetTester tester) =>
    tester.widget<FilledButton>(find.byType(FilledButton));

/// The dialog's field, apart from the composer's.
final Finder noteField = find.descendant(
  of: find.byType(AlertDialog),
  matching: find.byType(TextField),
);

void main() {
  testWidgets("a reply's selection menu offers it, after the fork", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: t.store)),
      ),
    );
    final reply = tester.widget<MessageSelection>(
      find.ancestor(
        of: find.text("Hello", findRichText: true),
        matching: find.byType(MessageSelection),
      ),
    );
    expect(reply.actions.map((action) => action.label), [
      "Copy reply",
      "Regenerate reply",
      "New chat from here",
      "Report reply",
    ]);
  });

  testWidgets("the dialog says what a report sends", (tester) async {
    await openReport(tester);
    expect(find.text(report.title), findsOne);
    expect(find.text(report.body), findsOne);
    expect(
      report.body,
      "Lexe can't read your chats, so this report sends Lexe the reply "
      "above, the model's name and anything you write here.",
    );
    expect(find.widgetWithText(TextField, report.note), findsOne);
    expect(find.widgetWithText(TextButton, "Cancel"), findsOne);
    expect(find.widgetWithText(FilledButton, "Send report"), findsOne);
  });

  testWidgets("\"Send report\" sends the reply and the note, busy until "
      "sent, then closes and says so", (tester) async {
    final t = await openReport(tester);
    final sent = Completer<ErrorView?>();
    t.answerReport = (node, note) => sent.future;
    await tester.enterText(noteField, "Wrong tide");
    await tester.tap(find.widgetWithText(FilledButton, "Send report"));
    await tester.pump();
    expect(t.reported, [(node: "node-2", note: "Wrong tide")]);
    expect(find.byType(Spinner), findsOne);
    expect(sendButton(tester).onPressed, isNull);

    sent.complete(null);
    await tester.pumpAndSettle();
    expect(find.text(report.title), findsNothing);
    expect(find.text("Report sent. Thank you."), findsOne);
    expect(t.reported, hasLength(1));
  });

  testWidgets("a failure says why, and the dialog stays to try again", (
    tester,
  ) async {
    final t = await openReport(tester);
    const words = "You have sent many reports today. Try again tomorrow.";
    t.answerReport = (node, note) async =>
        const ErrorView(kind: ErrorKind.rateLimited, message: words);
    await tester.tap(find.widgetWithText(FilledButton, "Send report"));
    await tester.pumpAndSettle();
    expect(t.reported, [(node: "node-2", note: "")]);
    expect(find.text(report.title), findsOne);
    expect(find.text(words), findsOne);
    expect(sendButton(tester).onPressed, isNotNull);
  });

  testWidgets("Cancel closes it, sending nothing", (tester) async {
    final t = await openReport(tester);
    await tester.tap(find.widgetWithText(TextButton, "Cancel"));
    await tester.pumpAndSettle();
    expect(find.text(report.title), findsNothing);
    expect(t.reported, isEmpty);
  });
}
