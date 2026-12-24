// A code from its mail's link: which links carry one, and where the app puts
// it, with `MainActivity.kt` played by a mock of its channel. The email
// form's in Settings is in `email_setting_test.dart`.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        LockedSessionView,
        SessionStep,
        SessionTask,
        SessionUpdate,
        SessionView,
        SetTimeZoneIntent,
        StartingSessionView,
        WorkingSessionView;
import 'package:flutter/foundation.dart'
    show debugDefaultTargetPlatformOverride;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart'
    show MethodCall, MethodChannel, StandardMethodCodec;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/code_link.dart' show CodeLinks, codeOfLink;

import 'account_number_test.dart' show recordCopies;
import 'fixtures.dart';
import 'sign_in_test.dart'
    show codeSignIn, codeSignUp, field, frames, show, signedOut, textOf;

/// The fake server's, which stands in for prod.
const origin = "https://app.lexe.bot";
const link = "$origin/code/app#1234-5678";

const channel = MethodChannel("lexe.bot/code_link");

/// `MainActivity.kt`, whose app `first` started: the calls it got.
List<String> android(WidgetTester tester, {String? first}) {
  final calls = <String>[];
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (
    call,
  ) async {
    calls.add(call.method);
    return first;
  });
  addTearDown(() {
    tester.binding.defaultBinaryMessenger
      ..setMockMethodCallHandler(channel, null)
      ..setMockMessageHandler(channel.name, null);
    channel.setMethodCallHandler(null);
  });
  return calls;
}

/// `link` opens the running app.
Future<void> arrive(WidgetTester tester, String link) async {
  await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
    channel.name,
    const StandardMethodCodec().encodeMethodCall(MethodCall("link", link)),
    (_) {},
  );
  await frames(tester);
}

/// The app at `session`, with its links open.
Future<TestStore> pumpApp(WidgetTester tester, SessionView session) async {
  tester.view.physicalSize =
      const Size(800, 1400) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..apply(SessionUpdate(session: session));
  final links = CodeLinks(() => t.store.server.web);
  await tester.pumpWidget(LexeBotApp(store: t.store, codeLinks: links));
  await links.open();
  await frames(tester);
  return t;
}

/// What the app sent, past the time zone it tells the client at start.
List<Object> sent(TestStore t) => [
  for (final intent in t.dispatched)
    if (intent is! SetTimeZoneIntent) intent,
];

final dialog = find.widgetWithText(AlertDialog, "Your code");

void main() {
  test("only the server's own link to a code carries one", () {
    for (final (link, code) in [
      ("$origin/code/app#1234-5678", "1234-5678"),
      ("$origin/code/app#12345678", "1234-5678"),
      ("$origin/code/app#ABCD-EF12", "abcd-ef12"),
      ("$origin/code/app#ABC123", "abc123"),
      ("HTTPS://APP.LEXE.BOT/code/app#1234-5678", "1234-5678"),
      ("http://app.lexe.bot/code/app#1234-5678", null),
      ("lexebot://app.lexe.bot/code/app#1234-5678", null),
      ("https://example.com/code/app#1234-5678", null),
      ("https://staging.lexe.bot/code/app#1234-5678", null),
      ("https://evilapp.lexe.bot/code/app#1234-5678", null),
      ("https://evil.app.lexe.bot/code/app#1234-5678", null),
      ("https://app.lexe.bot.evil.com/code/app#1234-5678", null),
      ("https://app.lexe.bot@evil.com/code/app#1234-5678", null),
      ("https://user@app.lexe.bot/code/app#1234-5678", null),
      ("$origin:8443/code/app#1234-5678", null),
      ("$origin/code#1234-5678", null),
      ("$origin/code/app/#1234-5678", null),
      ("$origin/Code/App#1234-5678", null),
      ("$origin/open#1234-5678", null),
      ("$origin/open", null),
      ("$origin/code/app?#1234-5678", null),
      ("$origin/code/app?a=b#1234-5678", null),
      ("$origin/code/app", null),
      ("$origin/code/app#", null),
      ("$origin/code/app#12345", null),
      ("$origin/code/app#1234567", null),
      ("$origin/code/app#123-456", null),
      ("$origin/code/app#1234--5678", null),
      ("$origin/code/app#1234-56789", null),
      ("$origin/code/app#1234-567é", null),
      ("$origin/code/app#1234-5678%0A", null),
      ("https://[/code/app#1234-5678", null),
      ("", null),
    ]) {
      expect(codeOfLink(link, origin), code, reason: link);
    }
  });

  test("a server's port is its links' too", () {
    const origin = "https://127.0.0.1:3300";
    expect(codeOfLink("$origin/code/app#abc123", origin), "abc123");
    expect(codeOfLink("https://127.0.0.1/code/app#abc123", origin), isNull);
  });

  for (final (name, step) in [
    ("sign-up", codeSignUp),
    ("sign-in", codeSignIn),
  ]) {
    testWidgets("at a $name's code step, the field takes each code, and "
        "nothing is sent", (tester) async {
      final calls = android(tester, first: "$origin/code/app#AAAA1111");
      final t = await pumpApp(tester, step);
      expect(calls, ["take"]);
      expect(textOf(tester, "Code"), "aaaa-1111");

      await tester.enterText(field("Code"), "typed");
      await arrive(tester, link);
      expect(textOf(tester, "Code"), "1234-5678");
      expect(dialog, findsNothing);
      expect(sent(t), isEmpty);
    });
  }

  testWidgets("a code waits while the client works, for the code step that "
      "may follow", (tester) async {
    android(tester, first: link);
    final t = await pumpApp(tester, const StartingSessionView());
    expect(dialog, findsNothing);
    await show(
      t,
      tester,
      const WorkingSessionView(
        task: SessionTask.signIn,
        step: SessionStep.contacting,
        steps: [SessionStep.stretching, SessionStep.contacting],
      ),
    );
    expect(dialog, findsNothing);
    await show(t, tester, codeSignIn);
    expect(textOf(tester, "Code"), "1234-5678");
    expect(dialog, findsNothing);
    expect(sent(t), isEmpty);
  });

  testWidgets("with no code step, a dialog shows the code to copy, and a "
      "newer code in its place", (tester) async {
    android(tester, first: link);
    final copied = recordCopies(tester);
    final t = await pumpApp(tester, const StartingSessionView());
    expect(dialog, findsNothing);
    await show(t, tester, signedOut);
    expect(dialog, findsOneWidget);
    expect(find.text("1234-5678"), findsOneWidget);
    expect(
      find.text(
        "This app isn't waiting for a code. Enter this code in the app "
        "where you requested it.",
      ),
      findsOneWidget,
    );
    await tester.tap(find.text("Copy"));
    await tester.pump();
    expect(copied, ["1234-5678"]);
    expect(find.text("Code copied"), findsOneWidget);

    await arrive(tester, "$origin/code/app#abc123");
    expect(dialog, findsOneWidget);
    expect(find.text("1234-5678"), findsNothing);
    expect(find.text("abc123"), findsOneWidget);

    // Closed, it is gone for good, and the next code opens another.
    await tester.tap(find.text("Close"));
    await tester.pumpAndSettle();
    await show(t, tester, signedOut);
    expect(dialog, findsNothing);
    await arrive(tester, link);
    expect(find.text("1234-5678"), findsOneWidget);
    expect(sent(t), isEmpty);
  });

  testWidgets("shows a code over the lock screen", (tester) async {
    android(tester);
    await pumpApp(tester, const LockedSessionView(account: "1234 567 894"));
    expect(dialog, findsNothing);
    await arrive(tester, link);
    expect(dialog, findsOneWidget);
  });

  testWidgets("shows a code over the chats", (tester) async {
    android(tester);
    final t = await pumpApp(tester, const StartingSessionView());
    t.signIn();
    await frames(tester);
    await arrive(tester, link);
    expect(dialog, findsOneWidget);
  });

  testWidgets("drops any other link", (tester) async {
    android(tester, first: "$origin/open");
    await pumpApp(tester, signedOut);
    await arrive(tester, "https://example.com/code/app#1234-5678");
    expect(dialog, findsNothing);
  });

  testWidgets("asks for no link but on Android", (tester) async {
    final calls = android(tester, first: link);
    for (final platform in TargetPlatform.values) {
      if (platform == TargetPlatform.android) continue;
      debugDefaultTargetPlatformOverride = platform;
      await CodeLinks(() => origin).open();
    }
    debugDefaultTargetPlatformOverride = null;
    expect(calls, isEmpty);
  });
}
