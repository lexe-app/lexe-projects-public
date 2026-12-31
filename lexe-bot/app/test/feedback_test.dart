// "Share feedback": the left bar's foot, which offers the open chat, both
// chat menus, which offer their chat once the device holds it, and a
// phone's Settings, which offers none, each only where the client can send
// it; and the form, which takes pictures only, at most 20 of at most 32 MiB
// and 100 MiB together, names them by place and a file it refuses by its
// name, holds all while it sends, keeps all on a failure, closes on Escape,
// and on a tap outside only while empty. The offered chat starts checked.

import 'dart:async' show Completer, FutureOr, unawaited;
import 'dart:convert' show base64Decode;
import 'dart:io' show FileSystemException;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        ChatUpdate,
        ChatsUpdate,
        ErrorKind,
        ErrorView,
        FileCache,
        ReadySessionView,
        SessionUpdate;
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/feedback.dart'
    show
        FeedbackDialog,
        feedback,
        maxPictureBytes,
        maxTotalBytes,
        shareFeedback;

import 'fixtures.dart';
import 'settings_fixture.dart' show overviewSettings;

const String title = "Look at my notes";
const String include = 'Include the chat "$title"';
const invitation =
    "Even if it worked, tell us what felt off or took too many steps.";
const disclosure =
    "When you send, Lexe's team gets a copy of the current branch of this "
    "chat as saved on this device. It can include messages, replies, "
    "model reasoning, saved instructions, and what the agent read and did. "
    "Uncheck to leave the chat out.";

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

/// A PNG named `name`, `length` bytes long by its size, whose bytes are
/// what `read` gives.
class StubFile extends XFile {
  StubFile(String name, {required this.read, int? length})
    : super.fromData(png, path: name, mimeType: "image/png", length: length);

  final Future<Uint8List> Function() read;

  @override
  Future<Uint8List> readAsBytes() => this.read();
}

/// The account on a client that has no key to seal feedback to.
final keylessAccount = AccountView(
  number: readyAccount.number,
  emailRefused: false,
  changingPassword: false,
  noRecoveryCode: false,
  fileCache: FileCache.mb100,
  modelConsent: true,
  sendsFeedback: false,
  erases: false,
  erasesEntries: false,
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
    ..apply(SessionUpdate(session: ReadySessionView(account: account)))
    ..apply(overviewSettings());
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pumpAndSettle();
  return t;
}

/// The form, open over a page, whose picker gives what `picks` holds next.
Future<TestStore> pumpForm(
  WidgetTester tester,
  List<FutureOr<List<XFile>>> picks,
) async {
  final t = TestStore()..signIn();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () => shareFeedback(
              context,
              t.store.sendFeedback!,
              chat: (id: "a", title: title, held: true),
              pickPictures: () async => picks.removeAt(0),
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

/// Whether the form is open, if under another page.
bool open() =>
    find.byType(FeedbackDialog, skipOffstage: false).evaluate().isNotEmpty;

/// The form's "Send feedback".
FilledButton sendButton(WidgetTester tester) =>
    tester.widget<FilledButton>(find.byType(FilledButton));

/// The form's field.
final Finder field = find.descendant(
  of: find.byType(FeedbackDialog),
  matching: find.byType(TextField),
);

/// The form's checkbox, if it offers a chat.
final Finder chatOption = find.descendant(
  of: find.byType(FeedbackDialog),
  matching: find.byType(CheckboxListTile),
);

bool? includesChat(WidgetTester tester) =>
    tester.widget<CheckboxListTile>(chatOption).value;

/// The pictures the form shows.
final Finder thumbnails = find.descendant(
  of: find.byType(FeedbackDialog),
  matching: find.byType(Image),
);

/// The names the form gives its pictures.
List<String?> names(WidgetTester tester) => [
  for (final image in tester.widgetList<Image>(thumbnails)) image.semanticLabel,
];

/// The remove button of screenshot `place`.
Finder removeButton(int place) => find.ancestor(
  of: find.byTooltip("Remove screenshot $place"),
  matching: find.byType(IconButton),
);

/// The words the form says when the call itself fails.
const notSent = "Couldn't send. Nothing was lost; try again.";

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
    final semantics = tester.ensureSemantics();
    final t = await pumpApp(tester);
    expect(
      tester.getSemantics(find.text("Share feedback")),
      isSemantics(label: "Share feedback", isButton: true),
    );
    semantics.dispose();
    await tapAndSettle(tester, find.text("Share feedback"));
    expect(find.text(feedback.title), findsWidgets);
    expect(chatOption, findsNothing);
    await tapAndSettle(tester, find.widgetWithText(TextButton, "Cancel"));
    expect(open(), isFalse);

    t.openChat([userBlock("1", "Hi"), replyBlock("2", "Hello")]);
    await tester.pumpAndSettle();
    await tapAndSettle(tester, find.text("Share feedback"));
    expect(find.text(include), findsOne);
    expect(includesChat(tester), isTrue);
    await tapAndSettle(tester, find.text(include));
    expect(includesChat(tester), isFalse);
    await tester.enterText(field, "The menu was hard to find.");
    await tapAndSettle(tester, find.widgetWithText(TextButton, "Cancel"));
    expect(open(), isFalse);
    expect(t.sentFeedback, isEmpty);

    await tapAndSettle(tester, find.text("Share feedback"));
    expect(includesChat(tester), isTrue);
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

    // The row's offered chat stays put as the open chat closes.
    const other = "Tide tables";
    t.apply(
      ChatsUpdate(chats: [chatSummary("a", title), chatSummary("b", other)]),
    );
    await tester.pumpAndSettle();
    await tester.longPress(find.widgetWithText(ChatTile, other));
    await tester.pumpAndSettle();
    await tapAndSettle(tester, menuItem);
    t.apply(const ChatUpdate(chat: null));
    await tester.pumpAndSettle();
    expect(find.text('Include the chat "$other"'), findsOne);
    expect(includesChat(tester), isTrue);
    await tester.enterText(field, "Its times are a day off.");
    await tester.pump();
    await tapAndSettle(tester, find.text("Send feedback"));
    expect(open(), isFalse);
    expect(t.sentFeedback.single.chat, "b");

    // A chat the log doesn't hold yet can't be included.
    t.apply(ChatsUpdate(chats: [chatSummary("a", title, held: false)]));
    await tester.pumpAndSettle();
    await tester.longPress(find.widgetWithText(ChatTile, title));
    await tester.pumpAndSettle();
    await tapAndSettle(tester, menuItem);
    expect(open(), isTrue);
    expect(chatOption, findsNothing);
    expect(find.text(disclosure), findsNothing);
  });

  testWidgets("a client that can't send it offers it nowhere", (tester) async {
    final t = await pumpApp(tester, account: keylessAccount);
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
    await pumpApp(tester, size: const Size(390, 844), account: keylessAccount);
    await tapAndSettle(tester, find.byTooltip("Settings"));
    final lock = find.text("Lock");
    await tester.ensureVisible(lock);
    await tester.pumpAndSettle();
    expect(lock, findsOne);
    expect(find.text("Share feedback"), findsNothing);
  });

  testWidgets("a phone's Settings has it, offering no chat", (tester) async {
    final t = await pumpApp(tester, size: const Size(390, 844));
    await tapAndSettle(tester, find.byTooltip("Settings"));
    final row = find.text("Share feedback");
    await tester.ensureVisible(row);
    await tester.pumpAndSettle();
    await tapAndSettle(tester, row);
    expect(open(), isTrue);
    expect(chatOption, findsNothing);
    await tester.enterText(field, "The menu was hard to find.");
    await tester.pump();
    await tapAndSettle(tester, find.text("Send feedback"));
    expect(t.sentFeedback.single.chat, isNull);
  });

  testWidgets("a wide screen's Settings leaves it to the left bar", (
    tester,
  ) async {
    await pumpApp(tester);
    await tapAndSettle(tester, find.byTooltip("Settings"));
    expect(find.text("Back to chats"), findsOne);
    expect(find.text("Share feedback"), findsNothing);
  });

  testWidgets("it says what it sends, and sends once it holds anything", (
    tester,
  ) async {
    final t = await pumpForm(tester, [shots(1)]);
    expect(find.text("Your feedback"), findsOne);
    expect(find.text(invitation), findsOne);
    expect(find.text("Add screenshots"), findsOne);
    expect(
      find.text(
        "Feedback includes your account number and app version. "
        "Leave sensitive details out of your text and screenshots.",
      ),
      findsOne,
    );
    expect(find.text(include), findsOne);
    expect(includesChat(tester), isTrue);
    expect(find.text(disclosure), findsOne);
    expect(sendButton(tester).onPressed, isNull);

    await tester.enterText(field, " ");
    await tester.pump();
    expect(sendButton(tester).onPressed, isNull);

    // A picture alone is enough.
    await tester.enterText(field, "");
    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(find.text("1 of 20"), findsOne);
    expect(names(tester), ["Screenshot 1"]);
    expect(sendButton(tester).onPressed, isNotNull);
    await tapAndSettle(tester, find.byTooltip("Remove screenshot 1"));
    expect(thumbnails, findsNothing);
    expect(sendButton(tester).onPressed, isNull);
    expect(t.sentFeedback, isEmpty);
  });

  testWidgets("it takes pictures only, up to 20 of at most 32 MiB", (
    tester,
  ) async {
    final notes = XFile.fromData(
      png,
      path: "notes.txt",
      mimeType: "text/plain",
    );
    // iOS and macOS give no media type, so the name tells it.
    final untyped = XFile.fromData(png, path: "shot3.png");
    final untypedNotes = XFile.fromData(png, path: "notes.txt");
    final large = StubFile(
      "large.png",
      read: () => fail("A file too large was read."),
      length: maxPictureBytes + 1,
    );
    await pumpForm(tester, [
      [...shots(2), untyped, notes, untypedNotes],
      [large, ...shots(1, from: 4)],
      shots(18, from: 5),
    ]);
    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(names(tester), ["Screenshot 1", "Screenshot 2", "Screenshot 3"]);
    expect(find.text("3 of 20"), findsOne);
    expect(
      find.text("Only PNG, JPEG, GIF and WebP pictures can be added."),
      findsOne,
    );

    // Refused by its size alone, by its name.
    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(thumbnails, findsExactly(4));
    expect(find.text('"large.png" is too large to add.'), findsOne);

    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(thumbnails, findsExactly(20));
    expect(find.text("20 of 20"), findsOne);
    expect(find.text("You can add up to 20 screenshots."), findsOne);
    final add = find.widgetWithText(OutlinedButton, "Add screenshots");
    expect(tester.widget<OutlinedButton>(add).onPressed, isNull);
  });

  testWidgets("it takes at most 100 MiB together, naming the file past it", (
    tester,
  ) async {
    /// A PNG named `name` whose file is `length` bytes.
    StubFile sized(String name, int length) => StubFile(
      name,
      read: () async => Uint8List(length)..setAll(0, png),
      length: length,
    );
    final full = [
      for (var i = 1; i <= 3; i++) sized("full$i.png", maxPictureBytes),
    ];
    final left = maxTotalBytes - 3 * maxPictureBytes;
    // Named as a chip names it, without its control characters.
    final over = StubFile(
      "screenshot\u0007-of-the-settings-page-on-a-phone.png",
      read: () => fail("A file past the cap was read."),
      length: left + 1,
    );
    await pumpForm(tester, [
      [...full, over, sized("fits.png", left)],
      shots(1),
      shots(1, from: 2),
    ]);
    String tooMuch(String name) =>
        "$name would make this too large. Remove a screenshot first.";
    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(thumbnails, findsExactly(4));
    expect(find.text(tooMuch('"screenshot-of-the-s…hone.png"')), findsOne);

    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(thumbnails, findsExactly(4));
    expect(find.text(tooMuch('"shot1.png"')), findsOne);

    // One removed, there is room again.
    await tapAndSettle(tester, find.byTooltip("Remove screenshot 1"));
    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(thumbnails, findsExactly(4));
    expect(find.textContaining("too large"), findsNothing);
  });

  testWidgets("it keeps the chat unchecked through edits, a failed send "
      "and retry", (tester) async {
    final t = await pumpForm(tester, [shots(3)]);
    await tapAndSettle(tester, find.text(include));
    await tester.enterText(field, "The tide table is a day off.");
    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(includesChat(tester), isFalse);
    expect(find.text(disclosure), findsNothing);

    final sent = Completer<ErrorView?>();
    t.answerFeedback = (text, pictures, chat) => sent.future;
    // A second press, before the button turns off, sends nothing more.
    await tester.tap(find.text("Send feedback"));
    await tester.tap(find.text("Send feedback"));
    await tester.pump();
    expect(t.sentFeedback.single.chat, isNull);
    expect(find.text("Sending"), findsOne);
    expect(find.byType(Spinner), findsOne);
    expect(sendButton(tester).onPressed, isNull);
    expect(tester.widget<TextField>(field).enabled, isFalse);
    expect(tester.widget<CheckboxListTile>(chatOption).onChanged, isNull);
    expect(tester.widget<IconButton>(removeButton(1)).onPressed, isNull);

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
    expect(includesChat(tester), isFalse);
    expect(find.text(disclosure), findsNothing);
    expect(sendButton(tester).onPressed, isNotNull);

    t.answerFeedback = (text, pictures, chat) async => null;
    await tapAndSettle(tester, find.text("Send feedback"));
    expect(open(), isFalse);
    expect(find.text("Sent. Thank you."), findsOne);
    expect(t.sentFeedback, hasLength(2));
    final last = t.sentFeedback.last;
    expect(last.text, "The tide table is a day off.");
    expect(last.pictures, [png, png, png]);
    expect(last.chat, isNull);
  });

  testWidgets("a file it can't read is named, and the rest are added", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    // A platform that takes no announcements.
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures();
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final moved = StubFile(
      "moved.png",
      read: () async => throw const FileSystemException("Gone"),
    );
    await pumpForm(tester, [
      [...shots(1), moved, ...shots(1, from: 3)],
    ]);
    await tapAndSettle(tester, find.text("Add screenshots"));
    expect(names(tester), ["Screenshot 1", "Screenshot 2"]);
    const unread = 'Couldn\'t read "moved.png".';
    expect(find.text(unread), findsOne);
    // There, it is read out as it shows.
    final line = tester.getSemantics(find.text(unread));
    expect(line.getSemanticsData().flagsCollection.isLiveRegion, isTrue);
    semantics.dispose();
  });

  testWidgets("send is off while a pick reads, and a pick that ends as it "
      "sends adds nothing", (tester) async {
    final read = Completer<Uint8List>();
    final picked = Completer<List<XFile>>();
    final t = await pumpForm(tester, [
      [StubFile("slow.png", read: () => read.future)],
      picked.future,
    ]);
    await tester.enterText(field, "Hi");
    await tester.pump();
    await tester.tap(find.text("Add screenshots"));
    await tester.pump();
    expect(sendButton(tester).onPressed, isNull);
    read.complete(png);
    await tester.pumpAndSettle();
    expect(thumbnails, findsOne);
    expect(sendButton(tester).onPressed, isNotNull);

    // Sent while the picker is open, what it gives is dropped.
    await tester.tap(find.text("Add screenshots"));
    await tester.pump();
    final sent = Completer<ErrorView?>();
    t.answerFeedback = (text, pictures, chat) => sent.future;
    await tester.tap(find.text("Send feedback"));
    await tester.pump();
    picked.complete(shots(2));
    await tester.pump();
    sent.complete(const ErrorView(kind: ErrorKind.network, message: notSent));
    await tester.pumpAndSettle();
    expect(find.text(notSent), findsOne);
    expect(thumbnails, findsOne);
  });

  testWidgets("a send that throws leaves it as it was, saying so", (
    tester,
  ) async {
    final t = await pumpForm(tester, []);
    await tester.enterText(field, "Hi");
    await tester.pump();
    t.answerFeedback = (text, pictures, chat) async =>
        throw Exception("The call failed.");
    await tapAndSettle(tester, find.text("Send feedback"));
    expect(open(), isTrue);
    expect(find.text(notSent), findsOne);
    expect(tester.widget<TextField>(field).enabled, isTrue);
    expect(sendButton(tester).onPressed, isNotNull);
  });

  testWidgets("sent, it closes its own route, under one opened since", (
    tester,
  ) async {
    final t = await pumpForm(tester, []);
    await tester.enterText(field, "Hi");
    await tester.pump();
    final sent = Completer<ErrorView?>();
    t.answerFeedback = (text, pictures, chat) => sent.future;
    await tester.tap(find.text("Send feedback"));
    await tester.pump();

    // As Settings opens from the Mac's menu bar.
    final navigator = Navigator.of(tester.element(find.byType(FeedbackDialog)));
    unawaited(
      navigator.push(
        MaterialPageRoute<void>(
          builder: (_) => const Scaffold(body: Text("Above")),
        ),
      ),
    );
    await tester.pumpAndSettle();
    sent.complete(null);
    await tester.pumpAndSettle();
    expect(open(), isFalse);
    expect(find.text("Above"), findsOne);
    expect(find.text("Sent. Thank you."), findsOne);
  });

  testWidgets(
    "Escape closes it whatever it holds, and not while it sends",
    (tester) async {
      // Empty, as it opens: its field focused on a computer, else the form.
      await pumpForm(tester, []);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(open(), isFalse);

      // Filled, its field left by the click outside it on the Mac, and kept
      // by the tap elsewhere.
      final t = await pumpForm(tester, [shots(1)]);
      await tester.enterText(field, "Hi");
      await tapAndSettle(tester, find.text("Add screenshots"));
      final focused = tester
          .widget<EditableText>(find.byType(EditableText))
          .focusNode
          .hasFocus;
      expect(focused, defaultTargetPlatform != TargetPlatform.macOS);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(open(), isFalse);
      expect(t.sentFeedback, isEmpty);

      final sending = await pumpForm(tester, []);
      await tester.enterText(field, "Hi");
      await tester.pump();
      final sent = Completer<ErrorView?>();
      sending.answerFeedback = (text, pictures, chat) => sent.future;
      await tester.tap(find.text("Send feedback"));
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
      expect(open(), isTrue);
      sent.complete(null);
      await tester.pumpAndSettle();
      expect(open(), isFalse);
    },
    variant: TargetPlatformVariant({
      TargetPlatform.android,
      TargetPlatform.macOS,
    }),
  );

  testWidgets("a tap outside closes it only while it holds nothing", (
    tester,
  ) async {
    await pumpForm(tester, [shots(1)]);
    await tester.enterText(field, "Hi");
    await tester.pump();
    await tester.tapAt(const Offset(4, 4));
    await tester.pumpAndSettle();
    expect(open(), isTrue);

    await tester.enterText(field, "");
    await tapAndSettle(tester, find.text("Add screenshots"));
    await tester.tapAt(const Offset(4, 4));
    await tester.pumpAndSettle();
    expect(open(), isTrue);

    await tapAndSettle(tester, find.byTooltip("Remove screenshot 1"));
    await tester.tapAt(const Offset(4, 4));
    await tester.pumpAndSettle();
    expect(open(), isFalse);
  });

  testWidgets("on a phone, a tap anywhere in a thumbnail's corner removes "
      "it", (tester) async {
    await pumpForm(tester, [shots(1)]);
    await tapAndSettle(tester, find.text("Add screenshots"));
    final thumbnail = tester.getRect(thumbnails);
    // The button is drawn at the corner, as on a computer.
    final button = tester.getRect(removeButton(1));
    expect(button.topRight, thumbnail.topRight + const Offset(-4, 4));

    // A tap past it, within the corner's 48 square.
    await tester.tapAt(thumbnail.topRight + const Offset(-44, 44));
    await tester.pumpAndSettle();
    expect(thumbnails, findsNothing);
  });
}
