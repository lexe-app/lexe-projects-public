// "Share feedback": the left bar's foot, which offers the open chat, both
// chat menus, which offer their chat once the device holds it, and a
// phone's Settings, which offers none, each only where the client can send
// it; and the form, which takes pictures
// only, at most 20, holds all while it sends, keeps all on a failure, and
// sends the chat only if ticked.

import 'dart:async' show Completer;
import 'dart:convert' show base64Decode;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        ChatsUpdate,
        ErrorKind,
        ErrorView,
        FileCache,
        ReadySessionView,
        SessionUpdate;
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/feedback.dart' show FeedbackDialog, feedback;

import 'fixtures.dart';

const String title = "Look at my notes";
const String include = 'Include the chat "$title"';

/// A 1x1 white PNG.
final png = base64Decode(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4//8/AAX+Av4N70a4"
  "AAAAAElFTkSuQmCC",
);

/// Screenshots named `shot<i>.png` from `from`, `count` of them.
List<XFile> shots(int count, {int from = 1}) => [
  for (var i = from; i < from + count; i++)
    XFile.fromData(png, path: "shot$i.png", mimeType: "image/png"),
];

/// The account on prod's client, which has no key to seal feedback to.
final prodAccount = AccountView(
  number: readyAccount.number,
  emailRefused: false,
  changingPassword: false,
  noRecoveryCode: false,
  fileCache: FileCache.mb100,
  modelConsent: true,
  sendsFeedback: false,
  erases: false,
  sync_: readyAccount.sync_,
);

/// The app in a window `size`, wide by default, signed in to `account`.
Future<TestStore> pumpApp(
  WidgetTester tester, {
  Size size = const Size(1280, 800),
  AccountView account = readyAccount,
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()
    ..signIn()
    ..apply(SessionUpdate(session: ReadySessionView(account: account)));
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pumpAndSettle();
  return t;
}

/// The form, open over a page, whose picker gives what `picks` holds next.
Future<TestStore> pumpForm(WidgetTester tester, List<List<XFile>> picks) async {
  final t = TestStore()..signIn();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () => showDialog<void>(
              context: context,
              builder: (_) => FeedbackDialog(
                send: t.store.sendFeedback!,
                chat: (id: "a", title: title, held: true),
                pickPictures: () async => picks.removeAt(0),
              ),
            ),
            child: const Text("Open"),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text("Open"));
  await tester.pumpAndSettle();
  return t;
}

/// Taps `finder` and lets what it starts settle.
Future<void> tapAndSettle(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

/// Whether the form shows.
bool open() => find.byType(FeedbackDialog).evaluate().isNotEmpty;

/// The form's "Send feedback".
FilledButton sendButton(WidgetTester tester) =>
    tester.widget<FilledButton>(find.byType(FilledButton));

/// The form's field.
final Finder field = find.descendant(
  of: find.byType(FeedbackDialog),
  matching: find.byType(TextField),
);

/// The pictures the form shows.
final Finder thumbnails = find.descendant(
  of: find.byType(FeedbackDialog),
  matching: find.byType(Image),
);

/// The open menu's "Share feedback", beside the left bar's.
final Finder menuItem = find.widgetWithText(
  PopupMenuItem<String>,
  "Share feedback",
);

/// The words of the open menu's items.
List<String> items(WidgetTester tester) => [
  for (final item in tester.widgetList<PopupMenuItem<String>>(
    find.byType(PopupMenuItem<String>),
  ))
    (item.child! as Text).data!,
];

void main() {
  testWidgets("the left bar's foot opens it, offering the open chat", (
    tester,
  ) async {
    final t = await pumpApp(tester);
    await tapAndSettle(tester, find.text("Share feedback"));
    expect(find.text(feedback.title), findsWidgets);
    expect(find.text(include), findsNothing);
    await tapAndSettle(tester, find.widgetWithText(TextButton, "Cancel"));
    expect(open(), isFalse);

    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pumpAndSettle();
    await tapAndSettle(tester, find.text("Share feedback"));
    expect(find.text(include), findsOne);
    expect(t.sentFeedback, isEmpty);
  });

  testWidgets("both chat menus offer it, with their chat once held", (
    tester,
  ) async {
    final t = await pumpApp(tester);
    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pumpAndSettle();

    await tapAndSettle(tester, find.byTooltip("Chat actions"));
    expect(items(tester), [
      "New chat on this home",
      "Export",
      "Share feedback",
      "Delete",
    ]);
    await tapAndSettle(tester, menuItem);
    expect(find.text(include), findsOne);
    await tapAndSettle(tester, find.widgetWithText(TextButton, "Cancel"));

    await tester.longPress(find.widgetWithText(ChatTile, title));
    await tester.pumpAndSettle();
    expect(items(tester), ["Rename", "Export", "Share feedback", "Delete"]);
    await tapAndSettle(tester, menuItem);
    expect(find.text(include), findsOne);
    await tapAndSettle(tester, find.widgetWithText(TextButton, "Cancel"));

    // A chat the log doesn't hold yet can't be included.
    t.apply(ChatsUpdate(chats: [chatSummary("a", title, held: false)]));
    await tester.pumpAndSettle();
    await tester.longPress(find.widgetWithText(ChatTile, title));
    await tester.pumpAndSettle();
    await tapAndSettle(tester, menuItem);
    expect(open(), isTrue);
    expect(find.text(include), findsNothing);
  });

  testWidgets("prod's client, which can't send it, offers it nowhere", (
    tester,
  ) async {
    final t = await pumpApp(tester, account: prodAccount);
    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pumpAndSettle();
    expect(find.text("Share feedback"), findsNothing);

    await tapAndSettle(tester, find.byTooltip("Chat actions"));
    expect(items(tester), ["New chat on this home", "Export", "Delete"]);
    await tester.tapAt(const Offset(4, 4));
    await tester.pumpAndSettle();
    await tester.longPress(find.widgetWithText(ChatTile, title));
    await tester.pumpAndSettle();
    expect(items(tester), ["Rename", "Export", "Delete"]);
    await tester.tapAt(const Offset(4, 4));
    await tester.pumpAndSettle();

    // Nor a phone's Settings.
    await pumpApp(tester, size: const Size(390, 844), account: prodAccount);
    await tapAndSettle(tester, find.byTooltip("Settings"));
    final lock = find.widgetWithText(ListTile, "Lock");
    await tester.ensureVisible(lock);
    await tester.pumpAndSettle();
    expect(lock, findsOne);
    expect(find.text("Share feedback"), findsNothing);
  });

  testWidgets("a phone's Settings has it, offering no chat", (tester) async {
    await pumpApp(tester, size: const Size(390, 844));
    await tapAndSettle(tester, find.byTooltip("Settings"));
    final row = find.widgetWithText(ListTile, "Share feedback");
    await tester.ensureVisible(row);
    await tester.pumpAndSettle();
    await tapAndSettle(tester, row);
    expect(open(), isTrue);
    expect(find.text(include), findsNothing);
  });

  testWidgets("a wide screen's Settings leaves it to the left bar", (
    tester,
  ) async {
    await pumpApp(tester);
    await tapAndSettle(tester, find.byTooltip("Settings"));
    expect(find.byType(Dialog), findsOne);
    expect(find.widgetWithText(ListTile, "Share feedback"), findsNothing);
  });

  testWidgets("it says what it sends, and sends once it holds anything", (
    tester,
  ) async {
    final t = await pumpForm(tester, [shots(1)]);
    expect(find.text("Your feedback"), findsOne);
    expect(find.text("What happened, and what did you expect?"), findsOne);
    expect(find.text("Add screenshots"), findsOne);
    expect(
      find.text(
        "Lexe can't read your chats. This sends only what you put here, "
        "with your account number and app version.",
      ),
      findsOne,
    );
    expect(find.text(include), findsOne);
    expect(sendButton(tester).onPressed, isNull);

    await tester.enterText(field, " ");
    await tester.pump();
    expect(sendButton(tester).onPressed, isNull);

    // A picture alone is enough.
    await tester.enterText(field, "");
    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(find.text("1 of 20"), findsOne);
    expect(sendButton(tester).onPressed, isNotNull);
    await tapAndSettle(tester, find.byTooltip("Remove shot1.png"));
    expect(thumbnails, findsNothing);
    expect(sendButton(tester).onPressed, isNull);
    expect(t.sentFeedback, isEmpty);
  });

  testWidgets("it takes pictures only, up to 20", (tester) async {
    final notes = XFile.fromData(
      png,
      path: "notes.txt",
      mimeType: "text/plain",
    );
    await pumpForm(tester, [
      [...shots(3), notes],
      shots(18, from: 4),
    ]);
    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(thumbnails, findsExactly(3));
    expect(find.text("3 of 20"), findsOne);
    expect(
      find.text("Only PNG, JPEG, GIF and WebP pictures can be added."),
      findsOne,
    );

    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(thumbnails, findsExactly(20));
    expect(find.text("20 of 20"), findsOne);
    expect(find.text("You can add up to 20 screenshots."), findsOne);
    final add = find.widgetWithText(OutlinedButton, "Add screenshots");
    expect(tester.widget<OutlinedButton>(add).onPressed, isNull);
  });

  testWidgets("it holds all while sending, keeps all on a failure, and "
      "sends the chat only if ticked", (tester) async {
    final t = await pumpForm(tester, [shots(3)]);
    await tester.enterText(field, "The tide table is a day off.");
    await tapAndSettle(tester, find.text("Add screenshots"));
    await tapAndSettle(tester, find.text(include));
    expect(
      find.text(
        "Lexe's team will be able to read this whole chat: every message and "
        "reply, and what the agent read and did in it.",
      ),
      findsOne,
    );

    final sent = Completer<ErrorView?>();
    t.answerFeedback = (text, pictures, chat) => sent.future;
    await tester.tap(find.text("Send feedback"));
    await tester.pump();
    expect(find.text("Sending"), findsOne);
    expect(find.byType(Spinner), findsOne);
    expect(sendButton(tester).onPressed, isNull);
    expect(tester.widget<TextField>(field).enabled, isFalse);
    final remove = find.ancestor(
      of: find.byTooltip("Remove shot1.png"),
      matching: find.byType(IconButton),
    );
    expect(tester.widget<IconButton>(remove).onPressed, isNull);

    // Neither Back, Cancel nor a tap outside closes it while it sends.
    await tester.binding.handlePopRoute();
    await tester.tapAt(const Offset(4, 4));
    await tester.pump();
    expect(open(), isTrue);
    final cancel = find.widgetWithText(TextButton, "Cancel");
    expect(tester.widget<TextButton>(cancel).onPressed, isNull);

    const words = "You have sent a lot of feedback today. Try again tomorrow.";
    sent.complete(const ErrorView(kind: ErrorKind.rateLimited, message: words));
    await tester.pumpAndSettle();
    expect(find.text(words), findsOne);
    expect(find.text("The tide table is a day off."), findsOne);
    expect(thumbnails, findsExactly(3));
    expect(sendButton(tester).onPressed, isNotNull);

    t.answerFeedback = (text, pictures, chat) async => null;
    await tapAndSettle(tester, find.text("Send feedback"));
    expect(open(), isFalse);
    expect(find.text("Sent. Thank you."), findsOne);
    expect(t.sentFeedback, hasLength(2));
    final last = t.sentFeedback.last;
    expect(last.text, "The tide table is a day off.");
    expect(last.pictures.map((picture) => picture.name), [
      "shot1.png",
      "shot2.png",
      "shot3.png",
    ]);
    expect(last.pictures.first.mediaType, "image/png");
    expect(last.pictures.first.data, png);
    expect(last.chat, "a");
  });

  testWidgets("unticked, it sends no chat", (tester) async {
    final t = await pumpForm(tester, []);
    await tester.enterText(field, "Hi");
    await tester.pump();
    await tapAndSettle(tester, find.text("Send feedback"));
    expect(t.sentFeedback.single.chat, isNull);
    expect(t.sentFeedback.single.pictures, isEmpty);
  });
}
