// "Report reply": where a reply offers it, the dialog it opens, and the mail
// that dialog starts, which holds nothing of the chat.

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/report.dart' show noMailApp, report;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show MessageSelection;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fixtures.dart';

/// The mail that the reply of [replyBlock] starts: its model named, and
/// nothing of the chat.
const String mail =
    "mailto:support@lexe.bot?subject=Report%20a%20reply"
    "&body=Model%3A%20deepseek-v4.1-flash%0D%0A%0D%0A"
    "What%20the%20reply%20said%2C%20and%20what%20was%20wrong%20with%20it%3A";

/// A chat with a reply, whose report dialog is open, with mail answered by
/// `launcher`.
Future<void> openReport(WidgetTester tester, RecordingLauncher launcher) async {
  UrlLauncherPlatform.instance = launcher;
  final t = TestStore()..signIn();
  t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(body: ChatPane(store: t.store)),
    ),
  );
  await tester.tap(find.byTooltip("Report reply"));
  await tester.pumpAndSettle();
}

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
      "Fork chat from here",
      "Report reply",
    ]);
  });

  testWidgets("the dialog says why to write, and \"Write an email\" starts "
      "the mail, then closes", (tester) async {
    final launcher = RecordingLauncher();
    await openReport(tester, launcher);
    expect(find.text(report.title), findsOne);
    expect(find.text(report.body), findsOne);
    expect(
      report.body,
      "Lexe can't read your chats, so we see a reply only if you send it to "
      "us. To report one that is harmful or wrong, write to support@lexe.bot "
      "and include what it said.",
    );

    await tester.tap(find.widgetWithText(FilledButton, "Write an email"));
    await tester.pumpAndSettle();
    expect(launcher.opened, [mail]);
    expect(find.text(report.title), findsNothing);
  });

  testWidgets("with no mail app, the dialog stays, and says so", (
    tester,
  ) async {
    final launcher = RecordingLauncher(opens: false);
    await openReport(tester, launcher);
    expect(find.text(noMailApp), findsNothing);

    await tester.tap(find.widgetWithText(FilledButton, "Write an email"));
    await tester.pumpAndSettle();
    expect(launcher.opened, [mail]);
    expect(find.text(report.title), findsOne);
    expect(find.text(noMailApp), findsOne);
  });

  testWidgets("\"Copy address\" copies it and says so, and \"Close\" closes", (
    tester,
  ) async {
    final launcher = RecordingLauncher();
    await openReport(tester, launcher);
    final copied = copies(tester);
    await tester.tap(find.widgetWithText(TextButton, "Copy address"));
    await tester.pumpAndSettle();
    expect(copied, ["support@lexe.bot"]);
    expect(find.text("Address copied"), findsOne);
    expect(find.text(report.title), findsOne);

    await tester.tap(find.widgetWithText(TextButton, "Close"));
    await tester.pumpAndSettle();
    expect(find.text(report.title), findsNothing);
    expect(launcher.opened, isEmpty);
  });
}
