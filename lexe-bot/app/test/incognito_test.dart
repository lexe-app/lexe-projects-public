// Incognito chats: how one starts, its mask, its composer, its turns, its
// end, what the app asks before it closes, and that nothing of one is kept.

import 'dart:convert' show latin1;
import 'dart:io' show Directory, File, IOOverrides, Link;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApproveIntent,
        ChooseModelIntent,
        ConfirmModelView,
        EndIncognitoIntent,
        Intent,
        LockIntent,
        PrivacyLevelView,
        RemoveIncognitoImageIntent,
        SendIncognitoIntent,
        SendIntent,
        SetIncognitoDraftIntent,
        StartIncognitoIntent,
        StopIntent;
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show MethodChannel, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:image_picker_platform_interface/image_picker_platform_interface.dart'
    show ImagePickerPlatform, MultiImagePickerOptions;
import 'package:lexe_bot/app.dart' show LexeBotApp, UpdateGate;
import 'package:lexe_bot/appearance.dart' show Appearance;
import 'package:lexe_bot/route/chat.dart' show ChatHeader, ChatPane;
import 'package:lexe_bot/route/signed_out.dart' show UpdateReadyPage;
import 'package:lexe_bot/send_key.dart' show SendKey;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/updater.dart' show FakeUpdater, UpdateReady, Updater;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;
import 'package:lexe_bot/widget/composer.dart'
    show Composer, ComposerState, PickPhotos, TakePhoto;
import 'package:lexe_bot/widget/model_switch.dart' show ModelSwitchWarning;

import 'composer_test.dart' show png;
import 'files_edit_test.dart' show macWindow, systemQuits;
import 'incognito_client.dart';
import 'phone_width_test.dart' show phone;
import 'readable_text.dart' show expectReadableText;

const desktop = Size(1200, 800);
const largePhone = Size(390, 844);
const smallPhone = Size(320, 568);

const onDesktop = TargetPlatformVariant({
  TargetPlatform.macOS,
  TargetPlatform.linux,
});
const onPhone = TargetPlatformVariant({
  TargetPlatform.iOS,
  TargetPlatform.android,
});
final onMac = TargetPlatformVariant.only(TargetPlatform.macOS);

const explanation =
    "lexe.bot and your devices do not save this chat. End it or close this "
    "tab, window or app to lose it. The model's host may briefly cache what "
    "it reads to answer faster. On a TEE route this cache is inside the "
    "enclave. Outside a TEE, the host reads what you send and may keep what "
    "its safety checks flag. Actions stay done, including files the agent "
    "writes or mail it sends. Your operating system can make a memory copy "
    "in swap or a crash dump.";
const endQuestion = "End this incognito chat?";
const endWords =
    "Its messages and drafts will disappear. Actions the agent already took "
    "stay done.";

final moreNewChats = find.byTooltip("More ways to start a chat");
final startItem = find.text("New incognito chat");
final field = find.descendant(
  of: find.byType(Composer),
  matching: find.byType(TextField),
);
final sendButton = find.ancestor(
  of: find.byTooltip(RegExp(r"^Send")),
  matching: find.byType(IconButton),
);
final endButton = find.ancestor(
  of: find.byWidgetPredicate(
    (widget) =>
        widget is Tooltip && widget.message == "End incognito chat" ||
        widget is Text && widget.data == "End incognito chat",
  ),
  matching: find.byWidgetPredicate((widget) => widget is ButtonStyleButton),
);
final headerMask = find.descendant(
  of: find.byType(ChatHeader),
  matching: find.byTooltip("Incognito chat"),
);

/// The app in a window of `size`, over `client`.
Future<IncognitoClient> pumpApp(
  WidgetTester tester, {
  Size size = desktop,
  IncognitoClient? client,
  Updater? updater,
}) async {
  await phone(tester, size: size);
  final over = client ?? IncognitoClient();
  await tester.pumpWidget(LexeBotApp(store: over.t.store, updater: updater));
  await tester.pumpAndSettle();
  return over;
}

/// Starts an incognito chat from the menu beside "New chat".
Future<void> start(WidgetTester tester) async {
  await tester.tap(moreNewChats);
  await tester.pumpAndSettle();
  await tester.tap(startItem);
  await tester.pumpAndSettle();
}

Future<void> type(WidgetTester tester, String text) async {
  await tester.enterText(field, text);
  await tester.pump();
}

Future<void> send(WidgetTester tester) async {
  await tester.tap(sendButton);
  await tester.pump();
  await tester.pump();
}

bool canSend(WidgetTester tester) =>
    tester.widget<IconButton>(sendButton).onPressed != null;

String typed(WidgetTester tester) =>
    tester.widget<TextField>(field).controller!.text;

/// What the app dispatched, but its words on focus and the like.
List<Intent> asked(IncognitoClient client) => [
  for (final intent in client.t.dispatched)
    if (intent
        case StartIncognitoIntent() ||
            EndIncognitoIntent() ||
            SetIncognitoDraftIntent() ||
            RemoveIncognitoImageIntent() ||
            SendIncognitoIntent() ||
            ChooseModelIntent() ||
            StopIntent() ||
            ApproveIntent())
      intent,
];

/// Draws until the app dispatched a `T`. A turn's spinner never settles.
Future<void> untilDispatched<T extends Intent>(
  WidgetTester tester,
  IncognitoClient client,
) async {
  final deadline = tester.binding.clock.fromNowBy(const Duration(seconds: 30));
  while (client.t.dispatched.whereType<T>().isEmpty) {
    if (tester.binding.clock.now().isAfter(deadline)) fail("No $T came");
    await tester.pump(const Duration(milliseconds: 16));
  }
}

/// Draws until `file`, which real work deletes, is gone.
Future<void> untilGone(WidgetTester tester, File file) async {
  final end = DateTime.now().add(const Duration(seconds: 30));
  while (file.existsSync()) {
    if (DateTime.now().isAfter(end)) fail("${file.path} is still there");
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 5)),
    );
    await tester.pump(const Duration(milliseconds: 16));
  }
}

/// Has path_provider name `path` for each folder asked for.
void mockTemporaryFolder(WidgetTester tester, String path) {
  final messenger = tester.binding.defaultBinaryMessenger;
  const paths = MethodChannel("plugins.flutter.io/path_provider");
  messenger.setMockMethodCallHandler(paths, (_) async => path);
  addTearDown(() => messenger.setMockMethodCallHandler(paths, null));
}

/// Whether the button `label` of a dialog has the focus.
bool focused(WidgetTester tester, String label) =>
    Focus.of(tester.element(find.text(label))).hasPrimaryFocus;

/// Whether the message box has it.
bool composing(WidgetTester tester) =>
    tester.widget<TextField>(field).focusNode!.hasPrimaryFocus;

Future<XFile?> _pickNothing() async => null;

/// Opens the chat pane alone over `client`'s new chat, with pickers.
Future<void> pumpPane(
  WidgetTester tester,
  IncognitoClient client, {
  TakePhoto takePhoto = _pickNothing,
  PickPhotos? pickPhotos,
}) async {
  client.t.store.dispatch(const StartIncognitoIntent());
  await tester.pump();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: Composer(
          store: client.t.store,
          chat: client.chat.id,
          run: null,
          takePhoto: takePhoto,
          pickPhotos: pickPhotos ?? (_) async => [],
        ),
      ),
    ),
  );
}

void main() {
  group("starting one", () {
    testWidgets("is offered only where the selected home offers it", (
      tester,
    ) async {
      final client = await pumpApp(
        tester,
        client: IncognitoClient(offered: false),
      );
      expect(find.text("New chat"), findsWidgets);
      expect(moreNewChats, findsNothing);
      client.offer(true);
      await tester.pump();
      expect(moreNewChats, findsOne);
    }, variant: onDesktop);

    testWidgets("is offered so on a phone", (tester) async {
      final client = await pumpApp(
        tester,
        size: smallPhone,
        client: IncognitoClient(offered: false),
      );
      expect(moreNewChats, findsNothing);
      client.offer(true);
      await tester.pump();
      expect(moreNewChats, findsOne);
      expect(tester.getSize(moreNewChats).height, greaterThanOrEqualTo(44));
    }, variant: onPhone);

    testWidgets(
      "opens an empty composer with the focus, and sends nothing",
      (tester) async {
        final client = await pumpApp(tester);
        await start(tester);
        expect(asked(client), [const StartIncognitoIntent()]);
        expect(headerMask, findsOne);
        expect(typed(tester), "");
        expect(find.text("Ask lexe.bot to do something"), findsOne);
        expect(composing(tester), isTrue);
        expect(
          find.text("lexe.bot and your devices do not save this chat."),
          findsOne,
        );
      },
      variant: onDesktop,
    );

    testWidgets("opens its page on a phone, and Back keeps the chat", (
      tester,
    ) async {
      final client = await pumpApp(tester, size: largePhone);
      await start(tester);
      expect(asked(client), [const StartIncognitoIntent()]);
      expect(headerMask, findsOne);
      await type(tester, "half a thought");

      await tester.tap(find.byTooltip("Chats"));
      await tester.pumpAndSettle();
      expect(find.byType(ChatTile), findsNWidgets(2));
      await tester.tap(find.byType(ChatTile).first);
      await tester.pumpAndSettle();
      expect(typed(tester), "half a thought");
    }, variant: onPhone);

    testWidgets("shows why the home refuses, and opens no page", (
      tester,
    ) async {
      final client = await pumpApp(tester, size: largePhone);
      client.t.onDispatch = (_) {};
      await start(tester);
      expect(find.byType(ChatPane), findsNothing);
      // The chat the user opens instead is the one that shows.
      await tester.tap(find.text("New chat"));
      await tester.pumpAndSettle();
      expect(find.byType(ChatPane), findsOne);
    }, variant: onPhone);
  });

  group("its mask", () {
    testWidgets("is in the row and the header, and explains the chat", (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await pumpApp(tester);
      await start(tester);
      final row = find.byType(ChatTile).first;
      expect(
        find.descendant(
          of: row,
          matching: find.bySemanticsLabel(RegExp("Incognito chat")),
        ),
        findsWidgets,
      );
      expect(
        find.descendant(
          of: find.byType(ChatTile).last,
          matching: find.bySemanticsLabel(RegExp("Incognito chat")),
        ),
        findsNothing,
      );
      expect(find.byTooltip("Rename chat"), findsNothing);

      await tester.tap(headerMask);
      await tester.pumpAndSettle();
      expect(find.text(explanation), findsOne);
      expect(focused(tester, "Close"), isTrue);
      await tester.tap(find.text("Close"));
      await tester.pumpAndSettle();
      expect(find.text(explanation), findsNothing);
      semantics.dispose();
    }, variant: onDesktop);

    for (final size in [smallPhone, largePhone, desktop]) {
      for (final (brightness, scale) in [
        (Brightness.light, 1.0),
        (Brightness.dark, 1.0),
        (Brightness.light, 1.5),
        (Brightness.dark, 2.0),
        (Brightness.light, 3.12),
      ]) {
        testWidgets(
          "and the chat's screens fit ${size.width} by ${size.height} at "
          "$scale in ${brightness.name}",
          (tester) async {
            tester.platformDispatcher
              ..textScaleFactorTestValue = scale
              ..platformBrightnessTestValue = brightness;
            addTearDown(tester.platformDispatcher.clearAllTestValues);
            final client = await pumpApp(tester, size: size);
            await start(tester);
            await type(tester, "Is this rash something to worry about?");
            await send(tester);
            client.reply("It may be. Tell me when it began.");
            await tester.pumpAndSettle();

            expectReadableText(tester);

            await tester.tap(headerMask);
            await tester.pumpAndSettle();
            expectReadableText(tester);
            expect(find.text("Close").hitTestable(), findsOne);
            await tester.tap(find.text("Close"));
            await tester.pumpAndSettle();

            await tester.tap(endButton.hitTestable());
            await tester.pumpAndSettle();
            expect(find.text("Cancel").hitTestable(), findsOne);
            expect(find.text("End chat").hitTestable(), findsOne);
          },
          variant: TargetPlatformVariant.only(
            size == desktop ? TargetPlatform.macOS : TargetPlatform.iOS,
          ),
        );
      }
    }
  });

  group("its composer", () {
    testWidgets("keeps the draft with the client alone", (tester) async {
      final client = await pumpApp(tester);
      await start(tester);
      await type(tester, "private words");
      expect(
        asked(client).last,
        SetIncognitoDraftIntent(chat: client.chat.id, text: "private words"),
      );
      expect(client.t.store.drafts, isEmpty);
      expect(client.t.store.draftsToCarry!.drafts, isEmpty);

      // Another chat's composer shows none of it, and this one's has it yet.
      await tester.tap(find.text("Look at my notes"));
      await tester.pumpAndSettle();
      expect(typed(tester), "");
      await tester.tap(find.byType(ChatTile).first);
      await tester.pumpAndSettle();
      expect(typed(tester), "private words");
    }, variant: onDesktop);

    testWidgets("asks the keyboard to learn nothing", (tester) async {
      await pumpApp(tester, size: largePhone);
      bool learns() =>
          tester.widget<TextField>(field).enableIMEPersonalizedLearning;
      await start(tester);
      expect(learns(), isFalse);
      await tester.tap(find.byTooltip("Chats"));
      await tester.pumpAndSettle();
      await tester.tap(find.text("Look at my notes"));
      await tester.pumpAndSettle();
      expect(learns(), isTrue);
    }, variant: onPhone);

    testWidgets("takes pictures only, and gives one up", (tester) async {
      final client = await pumpApp(tester);
      await start(tester);
      final composer = tester.state<ComposerState>(find.byType(Composer));
      await composer.take([
        XFile.fromData(png, path: "rash.png"),
        XFile.fromData(png, path: "letter.pdf"),
      ]);
      await tester.pumpAndSettle();
      expect(client.chat.images.single.name, "rash.png");
      expect(client.t.attached, isEmpty);
      expect(client.t.store.files(client.chat.id).value, isEmpty);
      expect(
        find.text(
          "An incognito chat takes JPEG, PNG, GIF and WebP images, so "
          "letter.pdf isn't attached.",
        ),
        findsOne,
      );
      expect(canSend(tester), isTrue);

      await tester.tap(find.byTooltip("Remove rash.png"));
      await tester.pumpAndSettle();
      expect(client.chat.images, isEmpty);
      expect(canSend(tester), isFalse);
    }, variant: onDesktop);

    testWidgets("deletes the camera's file once it is read", (tester) async {
      final folder = Directory.systemTemp.createTempSync("camera");
      addTearDown(() => folder.deleteSync(recursive: true));
      mockTemporaryFolder(tester, folder.path);
      final photo = File("${folder.path}/IMG_1.png")..writeAsBytesSync(png);
      final client = IncognitoClient();
      await pumpPane(tester, client, takePhoto: () async => XFile(photo.path));
      await tester.tap(find.byTooltip("Attach images"));
      await tester.pumpAndSettle();
      await tester.tap(find.text("Take photo"));
      await untilGone(tester, photo);
      expect(client.chat.images, hasLength(1));
    }, variant: onPhone);

    testWidgets("deletes what was picked only in the app's own folders", (
      tester,
    ) async {
      final root = Directory.systemTemp.createTempSync("picked");
      addTearDown(() => root.deleteSync(recursive: true));
      XFile photo(String path) {
        final file = File("${root.path}/$path");
        file.parent.createSync(recursive: true);
        file.writeAsBytesSync(png);
        return XFile(file.path);
      }

      // The two folders of the app, neither of which holds the other.
      mockTemporaryFolder(tester, "${root.path}/cache");
      IOOverrides.global = _SystemTemp(Directory("${root.path}/tmp"));
      addTearDown(() => IOOverrides.global = null);

      final own = photo("Documents/own.png");
      final beside = photo("tmp-of-another/beside.png");
      final copies = [photo("tmp/ios.png"), photo("cache/uuid/android.png")];
      final link = Link("${root.path}/tmp/link.png")..createSync(own.path);
      final out = XFile("${root.path}/tmp/../Documents/own.png");

      final client = IncognitoClient();
      await pumpPane(
        tester,
        client,
        pickPhotos: (_) async => [
          own,
          beside,
          XFile(link.path),
          out,
          ...copies,
        ],
      );
      await tester.tap(find.byTooltip("Attach images"));
      await tester.pumpAndSettle();
      await tester.tap(find.text("Photos"));
      // They go in order, so the last one gone means that each was seen to.
      await untilGone(tester, File(copies.last.path));
      expect(client.chat.images, hasLength(6));
      expect(File(copies.first.path).existsSync(), isFalse);
      for (final kept in [own, beside]) {
        expect(File(kept.path).readAsBytesSync(), png, reason: kept.path);
      }
    }, variant: onPhone);

    testWidgets("keeps the draft of a refused send", (tester) async {
      final client = await pumpApp(tester);
      await start(tester);
      client.refusal = "Your credit ran out.";
      await type(tester, "private words");
      await send(tester);
      await tester.pumpAndSettle();
      expect(find.text("Your credit ran out."), findsOne);
      expect(typed(tester), "private words");
      expect(client.chat.blocks, isEmpty);
    }, variant: onDesktop);

    testWidgets("gets back a message that the home refuses", (tester) async {
      final client = await pumpApp(tester);
      await start(tester);
      await type(tester, "first words");
      await send(tester);
      expect(typed(tester), "");
      await type(tester, "more");
      client.giveBack("Cloud is busy.");
      await tester.pumpAndSettle();
      expect(typed(tester), "first words\n\nmore");
      expect(client.chat.text, "first words\n\nmore");
    }, variant: onDesktop);
  });

  group("outside a TEE", () {
    /// A chat whose next message leaves the TEE, with a draft.
    Future<IncognitoClient> leaving(WidgetTester tester) async {
      final client = await pumpApp(tester);
      await start(tester);
      client.chat.confirm = const ConfirmModelView(
        model: "bay",
        level: PrivacyLevelView.unchecked,
        seen: "seen",
      );
      client.tell();
      await type(tester, "private words");
      await tester.pumpAndSettle();
      await send(tester);
      await tester.pumpAndSettle();
      return client;
    }

    testWidgets("Send asks first, and Cancel sends nothing", (tester) async {
      final client = await leaving(tester);
      final dialog = find.byType(ModelSwitchWarning);
      expect(dialog, findsOne);
      expect(focused(tester, "Cancel"), isTrue);
      expect(find.text("Don’t show again"), findsNothing);
      expect(
        find.descendant(
          of: dialog,
          matching: find.textContaining(RegExp("ZDR|zero data")),
        ),
        findsNothing,
      );
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();
      expect(client.chat.blocks, isEmpty);
      expect(typed(tester), "private words");
    }, variant: onDesktop);

    testWidgets("the answer goes before the message", (tester) async {
      final client = await leaving(tester);
      await tester.tap(find.widgetWithText(FilledButton, "Switch model"));
      await untilDispatched<SendIncognitoIntent>(tester, client);
      final [..., chosen, sent] = asked(client);
      expect(
        chosen,
        isA<ChooseModelIntent>()
            .having((i) => i.model, "model", "bay")
            .having((i) => i.seen, "seen", "seen"),
      );
      expect(sent, SendIncognitoIntent(chat: client.chat.id));
      expect(client.chat.blocks, hasLength(1));
    }, variant: onDesktop);
  });

  group("its turn", () {
    testWidgets(
      "streams, stops, and offers none of a saved chat's actions",
      (tester) async {
        final client = await pumpApp(tester);
        await start(tester);
        await type(tester, "private words");
        await send(tester);
        client.reply("Half an", streaming: true);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 500));
        await type(tester, "next");
        expect(sendButton, findsNothing);
        await tester.tap(find.byTooltip("Stop (Esc)"));
        await tester.pump();
        expect(asked(client).last, StopIntent(chat: client.chat.id));

        client.reply("Half an answer.");
        await tester.pumpAndSettle();
        expect(find.byTooltip("Copy message"), findsOne);
        expect(find.byTooltip("Copy reply"), findsOne);
        for (final saved in [
          "Edit message",
          "Regenerate reply",
          "New chat from here",
          "Continue",
          "Try again",
          "More actions",
        ]) {
          expect(find.byTooltip(saved), findsNothing, reason: saved);
          expect(find.text(saved), findsNothing, reason: saved);
        }
      },
      variant: onDesktop,
    );

    testWidgets("asks for an approval with no lasting answer", (tester) async {
      final client = await pumpApp(tester);
      await start(tester);
      await type(tester, "private words");
      await send(tester);
      client.ask("rm notes.txt");
      await tester.pumpAndSettle();
      expect(find.textContaining("Always allow"), findsNothing);
      await tester.tap(find.widgetWithText(FilledButton, "Allow"));
      await tester.pump();
      expect(
        asked(client).last,
        isA<ApproveIntent>().having((i) => i.chat, "chat", client.chat.id),
      );
    }, variant: onDesktop);
  });

  group("its end", () {
    testWidgets("is asked with Cancel focused, and clears the chat", (
      tester,
    ) async {
      final client = await pumpApp(tester);
      await start(tester);
      await type(tester, "private words");
      await send(tester);
      client.reply("A private answer.");
      await type(tester, "a later draft");
      await tester.pumpAndSettle();
      final id = client.chat.id;

      await tester.tap(endButton);
      await tester.pumpAndSettle();
      expect(find.text(endQuestion), findsOne);
      expect(find.text(endWords), findsOne);
      expect(focused(tester, "Cancel"), isTrue);
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();
      expect(client.held, hasLength(1));

      await tester.tap(endButton);
      await tester.pumpAndSettle();
      await tester.tap(find.text("End chat"));
      await tester.pumpAndSettle();
      expect(asked(client).last, EndIncognitoIntent(chat: id));
      expect(find.byType(ChatTile), findsOne);
      expect(find.textContaining("private"), findsNothing);
      expect(typed(tester), "");
      expect(composing(tester), isTrue);
    }, variant: onDesktop);

    testWidgets("is all that its row's menu holds", (tester) async {
      final client = await pumpApp(tester);
      await start(tester);
      await tester.tap(
        find.byType(ChatTile).first,
        buttons: 2, // The right button.
      );
      await tester.pumpAndSettle();
      expect(find.byType(PopupMenuItem<String>), findsOne);
      await tester.tap(
        find.descendant(
          of: find.byType(PopupMenuItem<String>),
          matching: find.text("End incognito chat"),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text("End chat"));
      await tester.pumpAndSettle();
      expect(client.held, isEmpty);
    }, variant: onDesktop);

    testWidgets("returns a phone to the list", (tester) async {
      final client = await pumpApp(tester, size: smallPhone);
      await start(tester);
      await type(tester, "private words");
      await send(tester);
      client.reply("A private answer.");
      await tester.pumpAndSettle();
      await tester.tap(endButton);
      await tester.pumpAndSettle();
      await tester.tap(find.text("End chat"));
      await tester.pumpAndSettle();
      expect(find.byType(ChatPane), findsNothing);
      expect(find.byType(ChatTile), findsOne);
      expect(find.textContaining("private"), findsNothing);
    }, variant: onPhone);

    testWidgets("drops the pictures drawn", (tester) async {
      await pumpApp(tester);
      await start(tester);
      final cache = PaintingBinding.instance.imageCache;
      final context = tester.element(field);
      await tester.runAsync(() => precacheImage(MemoryImage(png), context));
      expect(cache.currentSize, 1);
      await tester.tap(endButton);
      await tester.pumpAndSettle();
      await tester.tap(find.text("End chat"));
      await tester.pumpAndSettle();
      expect((cache.currentSize, cache.liveImageCount), (0, 0));
    }, variant: onDesktop);
  });

  group("closing the app", () {
    testWidgets("asks only while an incognito chat exists", (tester) async {
      final window = macWindow(tester);
      final client = await pumpApp(tester);
      expect(await systemQuits(tester), "exit");

      await start(tester);
      expect(await systemQuits(tester), "cancel");
      await tester.pumpAndSettle();
      expect(window, ["show"]);
      expect(find.text("Quit lexe.bot?"), findsOne);
      expect(
        find.text(
          "Your incognito chat will disappear. Actions the agent already took "
          "stay done.",
        ),
        findsOne,
      );
      expect(focused(tester, "Cancel"), isTrue);
      // A second request asks no second time.
      expect(await systemQuits(tester), "cancel");
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsOne);
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();
      expect(client.held, hasLength(1));

      client.t.store.dispatch(EndIncognitoIntent(chat: client.chat.id));
      await tester.pumpAndSettle();
      expect(await systemQuits(tester), "exit");
    }, variant: onMac);

    testWidgets("for an update says what it loses, and ends the chat", (
      tester,
    ) async {
      final updater = FakeUpdater();
      final client = await pumpApp(tester, updater: updater);
      await start(tester);
      updater.state.value = const UpdateReady("1.2.3-abc");
      await tester.pump(UpdateGate.quietTime);
      await tester.pumpAndSettle();
      final page = find.byType(UpdateReadyPage);
      expect(page, findsOne);
      final loses = find.textContaining("Your incognito chat will disappear.");
      expect(loses, findsOne);

      // A quit's question shows in the page's place.
      expect(await systemQuits(tester), "cancel");
      await tester.pumpAndSettle();
      expect(page, findsNothing);
      await tester.tap(find.text("Cancel"));
      await tester.pump(UpdateGate.quietTime);
      await tester.pumpAndSettle();
      expect(page, findsOne);

      await tester.tap(find.text("Restart to update"));
      await tester.pumpAndSettle();
      expect(client.held, isEmpty);
      expect(updater.installs.single!.drafts, isEmpty);
      expect(await systemQuits(tester), "exit");
      expect(loses, findsNothing);
    }, variant: onMac);
  });

  testWidgets("a lock drops the chat, and says nothing of it", (tester) async {
    final client = await pumpApp(tester);
    await start(tester);
    await type(tester, "private words");
    await send(tester);
    client.reply("A private answer.");
    await type(tester, "a later draft");
    await tester.pumpAndSettle();
    final ClientStore store = client.t.store..dispatch(const LockIntent());
    await tester.pumpAndSettle();
    expect(find.textContaining(RegExp("ncognito|private")), findsNothing);
    expect(store.chat.value, isNull);
    expect(store.blocks.length, 0);
    expect(store.hasIncognito, isFalse);
    expect(store.drafts, isEmpty);
  }, variant: onDesktop);

  testWidgets("nothing that the app keeps holds a word of it", (tester) async {
    final folder = Directory.systemTemp.createTempSync("kept");
    addTearDown(() => folder.deleteSync(recursive: true));
    mockTemporaryFolder(tester, folder.path);
    final messenger = tester.binding.defaultBinaryMessenger;
    // What the system would restore of the app.
    final restored = <Object?>[];
    final restoration = SystemChannels.restoration;
    messenger.setMockMethodCallHandler(restoration, (call) async {
      restored.add(call.arguments);
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(restoration, null));
    // A phone's picker copies what was picked for the app.
    final picker = ImagePickerPlatform.instance;
    final photo = File("${folder.path}/marker-rash.png")..writeAsBytesSync(png);
    ImagePickerPlatform.instance = _Picker(photo.path);
    addTearDown(() => ImagePickerPlatform.instance = picker);

    await phone(tester, size: largePhone);
    final client = IncognitoClient();
    final t = client.t;
    await tester.pumpWidget(
      LexeBotApp(
        store: t.store,
        appearance: Appearance.open(folder.path),
        sendKey: SendKey.open(folder.path),
      ),
    );
    await tester.pumpAndSettle();
    await start(tester);
    final id = client.chat.id;
    await type(tester, "marker-draft");
    await tester.tap(find.byTooltip("Attach images"));
    await tester.pumpAndSettle();
    await tester.tap(find.text("Photos"));
    await untilGone(tester, photo);
    expect(client.chat.images, hasLength(1));
    await tester.pumpAndSettle();
    await send(tester);
    client.reply("marker-answer");
    await type(tester, "marker-later");
    await tester.pumpAndSettle();
    expect(find.text("marker-answer"), findsOne);

    void nothingKept() {
      final store = t.store;
      final kept = [
        for (final entry in folder.listSync(recursive: true)) ...[
          entry.path,
          if (entry is File) latin1.decode(entry.readAsBytesSync()),
        ],
        "${store.drafts}",
        "${store.draftsToCarry!.drafts}",
        "$restored",
        for (final file in store.files(id).value) file.name,
      ];
      for (final word in ["marker", id]) {
        expect(kept.where((text) => text.contains(word)), isEmpty);
      }
      // Only the intents of an incognito chat carry its words.
      expect(t.dispatched.whereType<SendIntent>(), isEmpty);
      expect(t.attached, isEmpty);
    }

    nothingKept();
    await tester.tap(endButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text("End chat"));
    await tester.pumpAndSettle();
    nothingKept();
    expect(find.textContaining("marker"), findsNothing);
    expect(t.store.blocks.length, 0);
    expect(PaintingBinding.instance.imageCache.currentSize, 0);
    expect(PaintingBinding.instance.imageCache.liveImageCount, 0);
  }, variant: onPhone);

  testWidgets("the Mac's File menu offers one where the home does", (
    tester,
  ) async {
    final client = await pumpApp(tester);
    PlatformMenuItem? item() => tester
        .widget<PlatformMenuBar>(find.byType(PlatformMenuBar))
        .menus
        .whereType<PlatformMenu>()
        .expand((menu) => menu.menus)
        .where((item) => item.label == "New Incognito Chat")
        .firstOrNull;
    item()!.onSelected!();
    await tester.pumpAndSettle();
    expect(client.held, hasLength(1));
    expect(composing(tester), isTrue);
    client.offer(false);
    await tester.pumpAndSettle();
    expect(item(), isNull);
  }, variant: onMac);

  testWidgets("feedback never offers it", (tester) async {
    final client = await pumpApp(tester);
    await start(tester);
    await type(tester, "private words");
    await send(tester);
    client.reply("A private answer.");
    await tester.pumpAndSettle();
    await tester.tap(find.text("Share feedback"));
    await tester.pumpAndSettle();
    final dialog = find.byType(Dialog);
    expect(
      find.descendant(of: dialog, matching: find.textContaining("private")),
      findsNothing,
    );
    expect(find.byType(CheckboxListTile), findsNothing);
  }, variant: onDesktop);
}

/// Gives [folder] as the system's temporary folder.
final class _SystemTemp extends IOOverrides {
  _SystemTemp(this.folder);

  final Directory folder;

  @override
  Directory getSystemTempDirectory() => this.folder;
}

/// Picks the photo at [path].
class _Picker extends ImagePickerPlatform {
  _Picker(this.path);

  final String path;

  @override
  Future<List<XFile>> getMultiImageWithOptions({
    MultiImagePickerOptions options = const MultiImagePickerOptions(),
  }) async => [XFile(this.path)];
}
