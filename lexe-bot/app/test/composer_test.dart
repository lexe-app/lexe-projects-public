import 'dart:async' show Completer;
import 'dart:convert' show base64, utf8;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show FailedCallException, maxAttachmentBytes, maxAttachments;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        AttachmentView,
        ChatUpdate,
        ChatView,
        CheckingDepositView,
        ComposerUpdate,
        ComputerView,
        ErrorKind,
        ErrorView,
        FocusIntent,
        HomeKind,
        HomesUpdate,
        ModelPriceView,
        ModelView,
        ModelsUpdate,
        OnlineHomeState,
        PriceView,
        PrivacyLevelView,
        RunView,
        SendIntent,
        SendMode,
        SetModelIntent,
        SetSettingsIntent,
        SettingsUpdate,
        SettingsView,
        StopIntent,
        TapIntent,
        TypingIntent,
        UnsentUpdate;
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/chat.dart' show ChatHeader, ChatPane;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/style.dart' show LxIcons, LxPalette, LxTheme, Space;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/composer.dart'
    show Composer, ComposerState, PickFiles, PickPhotos, TakePhoto;
import 'package:lexe_bot/widget/effort.dart' show EffortPicker;
import 'package:lexe_bot/widget/level.dart' show LevelGlyph;
import 'package:lexe_bot/widget/models.dart' show ModelChoice, ModelPicker;
import 'package:lexe_bot/widget/pick_menu.dart' show PickCaption;

import 'drops.dart' show dragFiles, dropFiles, dropFolder;
import 'fake.dart'
    show drawUntil, startFake, until, untilShown, waitForSettings;
import 'fixtures.dart';
import 'phone_width_test.dart' as width_test show phone;

Future<TestStore> pumpComposer(
  WidgetTester tester, {
  RunView? run,
  String? chat = "a",
  List<XFile> picked = const [],
  PickFiles? pickFiles,
  PickPhotos? pickPhotos,
  TakePhoto? takePhoto,
}) async {
  final t = TestStore();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: Composer(
          store: t.store,
          chat: chat,
          run: run,
          pickFiles: pickFiles ?? () async => picked,
          pickPhotos: pickPhotos ?? (_) async => [],
          takePhoto: takePhoto ?? () async => null,
        ),
      ),
    ),
  );
  return t;
}

/// A picked file `name` of five bytes.
XFile pickedFile(String name) => XFile.fromData(Uint8List(5), path: name);

/// A PNG of 4 by 2 pixels, half transparent.
final Uint8List png = base64.decode(
  "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAYAAAB/qH1jAAAAEUlEQVR4nGP4z8DQgIwZ0AUA0Y4L"
  "+S7KWhwAAAAASUVORK5CYII=",
);

/// Taps the paperclip, which opens a menu on phones and Files on desktops.
Future<void> tapPaperclip(WidgetTester tester) async {
  await tester.tap(find.byTooltip("Attach files"));
  await tester.pump();
}

Future<void> chooseAttachment(WidgetTester tester, String label) async {
  await tapPaperclip(tester);
  await tester.pumpAndSettle();
  await tester.tap(find.text(label));
  // The sheet can close while an attachment is still uploading.
  final deadline = tester.binding.clock.fromNowBy(const Duration(seconds: 10));
  do {
    await tester.pump(const Duration(milliseconds: 16));
    if (tester.binding.clock.now().isAfter(deadline)) {
      fail("The attachment menu did not close.");
    }
  } while (find.byType(BottomSheet).evaluate().isNotEmpty);
}

/// Whether the composer's Send is on.
bool canSend(WidgetTester tester) =>
    tester
        .widget<IconButton>(
          find.ancestor(
            of: find.byTooltip("Send"),
            matching: find.byType(IconButton),
          ),
        )
        .onPressed !=
    null;

const notes = AttachmentView(
  hash: "hash-notes.txt",
  name: "notes.txt",
  mediaType: "text/plain",
  size: 5,
);

const imageLine =
    "This model can't see images, so it gets the file but not the picture.";

/// What each of the models is charged.
const price = ModelPriceView(
  reads: PriceView(perWords: "1.3", perTokens: "900"),
  recent: PriceView(perWords: "0.02", perTokens: "15"),
  writes: PriceView(perWords: "3.0", perTokens: "2,175"),
);

/// The default, which sees images, and one that doesn't.
const models = [
  ModelView(
    id: "deepseek-v4.1-flash",
    name: "DeepSeek V4.1 Flash 1214",
    default_: true,
    relativeCost: 1,
    price: price,
    seesImages: true,
    level: PrivacyLevelView.tee,
  ),
  ModelView(
    id: "glm-5.3",
    name: "GLM 5.3",
    default_: false,
    relativeCost: 3.5,
    price: price,
    seesImages: false,
    level: PrivacyLevelView.tee,
  ),
];

/// A model's name of 60 characters.
const sixty = "A model whose name runs on, as a provider may write it: v2.1";

/// Draws a tap's effects: a menu opened or closed, or a pick, which its
/// item passes on after a frame.
Future<void> settle(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 500));
}

/// Picks `name` in the composer's model picker.
Future<void> pickModel(
  WidgetTester tester,
  String name, {
  PointerDeviceKind kind = PointerDeviceKind.touch,
}) async {
  await tester.tap(find.byType(ModelPicker), kind: kind);
  await settle(tester);
  await tester.tap(
    find.descendant(of: find.byType(MenuItemButton), matching: find.text(name)),
    kind: kind,
  );
  await settle(tester);
}

/// Draws the store's updates, then opens the composer's picker and closes
/// it again; its locks' levels.
Future<List<PrivacyLevelView>> pickerLocks(WidgetTester tester) async {
  await tester.pump();
  await tester.tap(find.byType(ModelPicker));
  await settle(tester);
  expect(find.byType(ModelChoice), findsNWidgets(models.length));
  final glyphs = tester.widgetList<LevelGlyph>(find.byType(LevelGlyph));
  final levels = [for (final glyph in glyphs) glyph.level];
  await tester.tapAt(Offset.zero);
  await settle(tester);
  return levels;
}

final desktop = TargetPlatformVariant.only(TargetPlatform.macOS);

/// The settings, naming `model`, fixed if `fixed`, and `effort`, fixed if
/// `effortFixed`, for new chats, the others not as they start: not read to
/// the log's end yet if `loading`, and with a change on its way if `pending`.
SettingsView settingsNaming(
  String? model, {
  bool fixed = false,
  String? effort,
  bool effortFixed = false,
  bool loading = false,
  bool pending = false,
}) => SettingsView(
  effort: effort,
  effortFixed: effortFixed,
  model: model,
  modelFixed: fixed,
  newChatModel: model ?? "deepseek-v4.1-flash",
  mode: ApprovalMode.auto,
  send: sendAsk,
  memory: false,
  loading: loading,
  pending: pending,
  about: aboutNothing,
  deposit: const CheckingDepositView(),
  earlierDeposits: const [],
  verification: unverified,
  version: "lexe.bot 0.1.2",
);

void main() {
  testWidgets("on a desktop, Enter sends", (tester) async {
    final t = await pumpComposer(tester);
    await tester.enterText(find.byType(TextField), "Hello");
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();

    expect(t.dispatched, [
      const FocusIntent(chat: "a"),
      const TypingIntent(chat: "a"),
      const SendIntent(chat: "a", text: "Hello"),
    ]);
    expect(find.text("Hello"), findsNothing);
  }, variant: desktop);

  testWidgets("on a desktop, Shift+Enter doesn't send", (tester) async {
    final t = await pumpComposer(tester);
    await tester.enterText(find.byType(TextField), "Hello");
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pump();

    expect(t.dispatched.whereType<SendIntent>(), isEmpty);
    expect(find.text("Hello"), findsOneWidget);
  }, variant: desktop);

  testWidgets("Enter that ends an input method's composing doesn't send", (
    tester,
  ) async {
    final t = await pumpComposer(tester);
    await tester.showKeyboard(find.byType(TextField));
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: "にほん",
        selection: TextSelection.collapsed(offset: 3),
        composing: TextRange(start: 0, end: 3),
      ),
    );
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();

    expect(t.dispatched.whereType<SendIntent>(), isEmpty);
  }, variant: desktop);

  testWidgets("on a desktop, Escape stops a running turn", (tester) async {
    final t = await pumpComposer(tester, run: RunView.thinking);
    await tester.showKeyboard(find.byType(TextField));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();

    expect(t.dispatched.last, const StopIntent(chat: "a"));
  }, variant: desktop);

  testWidgets(
    "on a phone, Enter doesn't send",
    (tester) async {
      final t = await pumpComposer(tester);
      await tester.enterText(find.byType(TextField), "Hello");
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();

      expect(t.dispatched.whereType<SendIntent>(), isEmpty);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  testWidgets(
    "sends `typing` at each change the user makes to the text, and no other",
    (tester) async {
      final t = await pumpComposer(tester);
      await tester.enterText(find.byType(TextField), "H");
      await tester.enterText(find.byType(TextField), "He");
      await tester.tap(find.byTooltip("Send"));
      await tester.enterText(find.byType(TextField), "A");
      expect(t.dispatched.whereType<TypingIntent>().length, 3);

      // A rewind's text is no keystroke.
      t.apply(const ComposerUpdate(chat: "a", text: "Draft", attachments: []));
      await tester.pump();
      expect(find.text("Draft"), findsOneWidget);
      expect(t.dispatched.whereType<TypingIntent>().length, 3);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  testWidgets(
    "its button stops a running turn while it is empty",
    (tester) async {
      final t = await pumpComposer(tester, run: RunView.thinking);
      await tester.tap(find.byTooltip("Stop"));
      expect(t.dispatched.last, const StopIntent(chat: "a"));

      // With text, it sends instead, which steers the turn.
      await tester.enterText(find.byType(TextField), "Faster");
      await tester.pump();
      await tester.tap(find.byTooltip("Send"));
      expect(t.dispatched.last, const SendIntent(chat: "a", text: "Faster"));
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  testWidgets("its Stop is outlined while the turn waits for the user", (
    tester,
  ) async {
    Color? fill() => tester
        .widget<IconButton>(find.widgetWithIcon(IconButton, LxIcons.stop))
        .style
        ?.backgroundColor
        ?.resolve({});
    await pumpComposer(tester, run: RunView.waitingApproval);
    expect(fill(), Colors.transparent);

    await pumpComposer(tester, run: RunView.tool);
    expect(fill(), LxPalette.light.foreground);
  });

  testWidgets(
    "a new chat starts on the model chosen for it",
    (tester) async {
      final t = await pumpComposer(tester, chat: null);
      t.store.newChatModel.value = "kimi-k3";
      await tester.enterText(find.byType(TextField), "Hello");
      await tester.pump();
      await tester.tap(find.byTooltip("Send"));
      expect(
        t.dispatched.last,
        const SendIntent(text: "Hello", model: "kimi-k3"),
      );
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  testWidgets("sends `tap` at each tap in it, focused or not", (tester) async {
    final t = await pumpComposer(tester);
    final box = find.byType(TextField);
    await tester.tap(box);
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(box);
    await tester.pump(const Duration(seconds: 1));
    expect(t.dispatched.whereType<TapIntent>().length, 2);
    expect(t.dispatched.whereType<FocusIntent>().length, 1);
  });

  testWidgets("takes a rewind's text", (tester) async {
    final t = await pumpComposer(tester);
    t.apply(const ComposerUpdate(chat: "a", text: "Draft", attachments: []));
    await tester.pump();
    expect(find.text("Draft"), findsOneWidget);
  });

  testWidgets("takes back only its own refused send, and only while empty", (
    tester,
  ) async {
    final t = await pumpComposer(tester, chat: null);
    final box = find.byType(TextField);
    await tester.enterText(box, "Refused");
    await tester.pump();
    await tester.tap(find.byTooltip("Send"));
    await tester.pump();
    expect(find.text("Refused"), findsNothing);
    t.apply(const UnsentUpdate(chat: null, text: "Refused", attachments: []));
    await tester.pump();
    expect(find.text("Refused"), findsOneWidget);

    // Another chat's goes to that chat's draft, while it is empty.
    await tester.enterText(box, "");
    t.apply(const UnsentUpdate(chat: "b", text: "Elsewhere", attachments: []));
    t.apply(const UnsentUpdate(chat: "b", text: "Again", attachments: []));
    await tester.pump();
    expect(find.text("Elsewhere"), findsNothing);
    expect(t.store.drafts["b"], "Elsewhere");

    // Never over what the user has typed since.
    await tester.enterText(box, "Typed since");
    t.apply(
      const UnsentUpdate(chat: null, text: "Refused again", attachments: []),
    );
    await tester.pump();
    expect(find.text("Typed since"), findsOneWidget);
  });

  group("phone attachment menu", () {
    final phone = TargetPlatformVariant.only(TargetPlatform.iOS);
    const labels = ["Take photo", "Photos", "Files"];

    testWidgets(
      "offers the three sources in order",
      (tester) async {
        await pumpComposer(tester);
        await tapPaperclip(tester);
        await tester.pumpAndSettle();
        final tiles = tester.widgetList<ListTile>(find.byType(ListTile));
        expect([for (final tile in tiles) (tile.title! as Text).data], labels);
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.iOS,
        TargetPlatform.android,
      }),
    );

    testWidgets(
      "hides selection controls over the sheet and keeps the draft selected",
      (tester) async {
        final pixelRatio = tester.view.devicePixelRatio;
        tester.view.physicalSize = const Size(320, 640) * pixelRatio;
        tester.view.viewInsets = FakeViewPadding(bottom: 236 * pixelRatio);
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetViewInsets);
        final store = TestStore().store;
        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: Scaffold(
              body: Column(
                children: [
                  const Spacer(),
                  Composer(store: store, chat: "a", run: null),
                ],
              ),
            ),
          ),
        );
        await tester.enterText(find.byType(TextField), "Garden notes");
        await tester.pump();
        final text = tester.state<EditableTextState>(find.byType(EditableText));
        final render = text.renderEditable;
        final point = render.getLocalRectForCaret(
          const TextPosition(offset: 3),
        );
        await tester.tapAt(render.localToGlobal(point.center));
        const selection = TextSelection(baseOffset: 0, extentOffset: 6);
        text.userUpdateTextEditingValue(
          text.textEditingValue.copyWith(selection: selection),
          SelectionChangedCause.longPress,
        );
        await tester.pump();
        expect(text.showToolbar(), isTrue);
        await tester.pumpAndSettle();
        expect(text.selectionOverlay?.handlesAreVisible, isTrue);
        expect(text.selectionOverlay?.toolbarIsVisible, isTrue);

        await tapPaperclip(tester);
        await tester.pumpAndSettle();
        expect(find.byType(BottomSheet), findsOne);
        expect(text.selectionOverlay?.handlesAreVisible ?? false, isFalse);
        expect(text.selectionOverlay?.toolbarIsVisible ?? false, isFalse);
        expect(text.widget.focusNode.hasFocus, isTrue);
        expect(tester.testTextInput.isVisible, isTrue);
        expect(text.textEditingValue.selection, selection);

        Navigator.of(tester.element(find.byType(BottomSheet))).pop();
        await tester.pumpAndSettle();
        expect(text.widget.focusNode.hasFocus, isTrue);
        expect(tester.testTextInput.isVisible, isTrue);
        expect(text.textEditingValue.selection, selection);
        tester.testTextInput.updateEditingValue(
          const TextEditingValue(
            text: "More notes",
            selection: TextSelection.collapsed(offset: 4),
          ),
        );
        await tester.pump();
        expect(text.textEditingValue.text, "More notes");
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.iOS,
        TargetPlatform.android,
      }),
    );

    testWidgets("uploads the result from each picker", (tester) async {
      final calls = <String>[];
      final t = await pumpComposer(
        tester,
        takePhoto: () async {
          calls.add("camera");
          return XFile.fromData(png, path: "image_picker_ABC-123.png");
        },
        pickPhotos: (limit) async {
          calls.add("photos");
          expect(limit, maxAttachments() - 1);
          return [
            XFile.fromData(png, path: "first.png"),
            XFile.fromData(png, path: "second.png"),
          ];
        },
        pickFiles: () async {
          calls.add("files");
          return [pickedFile("notes.txt")];
        },
      );
      for (final (label, name) in [
        ("Take photo", "Photo.png"),
        ("Photos", "second.png"),
        ("Files", "notes.txt"),
      ]) {
        await chooseAttachment(tester, label);
        await drawUntil(tester, () => t.attached.contains(name), what: name);
      }
      final files = t.store.files("a").value;
      expect(calls, ["camera", "photos", "files"]);
      expect(t.attached, ["Photo.png", "first.png", "second.png", "notes.txt"]);
      expect(
        [for (final file in files) file.mediaType],
        ["image/png", "image/png", "image/png", "text/plain"],
      );
      expect(find.byTooltip("Remove Photo.png"), findsOne);
      expect(find.byTooltip("Remove first.png"), findsOne);
      expect(find.byTooltip("Remove second.png"), findsOne);
      expect(find.text("notes.txt"), findsOne);
    }, variant: phone);

    testWidgets(
      "numbers temporary photo names around names already in use",
      (tester) async {
        final generated = switch (defaultTargetPlatform) {
          TargetPlatform.iOS => [
            "image_picker_ABC-123.png",
            "image_picker_ABC-456.png",
          ],
          _ => ["100004.png", "scaled_image_picker.png"],
        };
        final t = await pumpComposer(
          tester,
          picked: [pickedFile("Photo.png"), pickedFile("100004.png")],
          pickPhotos: (_) async => [
            XFile.fromData(png, path: generated[0], mimeType: "image/apng"),
            XFile.fromData(png, path: generated[1]),
            XFile.fromData(png, path: "Photo 2.png"),
          ],
        );
        await chooseAttachment(tester, "Files");
        await drawUntil(tester, () => t.attached.length == 2);
        await chooseAttachment(tester, "Photos");
        await drawUntil(tester, () => t.attached.length == 5);
        expect(t.attached, [
          "Photo.png",
          "100004.png",
          "Photo 3.png",
          "Photo 4.png",
          "Photo 2.png",
        ]);
        expect(t.store.files("a").value[2].mediaType, "image/apng");
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.iOS,
        TargetPlatform.android,
      }),
    );

    for (final label in labels) {
      testWidgets("canceling $label keeps the draft", (tester) async {
        final calls = <String>[];
        final t = await pumpComposer(
          tester,
          takePhoto: () async {
            calls.add("Take photo");
            return null;
          },
          pickPhotos: (_) async {
            calls.add("Photos");
            return [];
          },
          pickFiles: () async {
            calls.add("Files");
            return [];
          },
        );
        await tester.enterText(find.byType(TextField), "My draft");
        await chooseAttachment(tester, label);
        expect(calls, [label]);
        expect(find.byType(BottomSheet), findsNothing);
        expect(find.text("My draft"), findsOne);
        expect(t.store.drafts["a"], "My draft");
        expect(t.store.files("a").value, isEmpty);
        expect(t.attached, isEmpty);
      }, variant: phone);
    }

    testWidgets("reports refused camera permission and keeps the draft", (
      tester,
    ) async {
      final t = await pumpComposer(
        tester,
        takePhoto: () async =>
            throw PlatformException(code: "camera_access_denied"),
      );
      await tester.enterText(find.byType(TextField), "My draft");
      await chooseAttachment(tester, "Take photo");
      expect(find.text("Camera access was denied."), findsOne);
      expect(find.text("My draft"), findsOne);
      expect(t.store.drafts["a"], "My draft");
      expect(t.attached, isEmpty);
    }, variant: phone);

    testWidgets("refuses oversized or excess camera pictures by name", (
      tester,
    ) async {
      var photo = XFile.fromData(
        png,
        path: "image_picker_ABC-123.png",
        length: maxAttachmentBytes() + 1,
      );
      final full = [for (var i = 0; i < maxAttachments(); i++) "file$i.txt"];
      final t = await pumpComposer(
        tester,
        takePhoto: () async => photo,
        picked: full.map(pickedFile).toList(),
      );
      await chooseAttachment(tester, "Take photo");
      expect(find.text("Photo.png is over 33 MB."), findsOne);
      expect(t.attached, isEmpty);

      await chooseAttachment(tester, "Files");
      await drawUntil(tester, () => t.attached.length == full.length);
      photo = XFile.fromData(png, path: "image_picker_ABC-456.png");
      await chooseAttachment(tester, "Take photo");
      expect(
        find.text(
          "A message can have at most 10 files, so Photo.png "
          "isn't attached.",
        ),
        findsOne,
      );
      expect(t.attached, full);
    }, variant: phone);

    testWidgets("asks for the available slots and checks every photo", (
      tester,
    ) async {
      final existing = [
        for (var i = 0; i < maxAttachments() - 2; i++) "file$i.txt",
      ];
      final t = await pumpComposer(
        tester,
        picked: existing.map(pickedFile).toList(),
        pickPhotos: (limit) async {
          expect(limit, 2);
          // A system picker fallback can return more than requested.
          return [
            XFile.fromData(png, path: "first.png"),
            XFile.fromData(
              png,
              path: "large.png",
              length: maxAttachmentBytes() + 1,
            ),
            XFile.fromData(png, path: "second.png"),
            XFile.fromData(png, path: "extra.png"),
          ];
        },
      );
      await chooseAttachment(tester, "Files");
      await drawUntil(tester, () => t.attached.length == existing.length);
      await chooseAttachment(tester, "Photos");
      await drawUntil(tester, () => t.attached.length == maxAttachments());
      expect(find.text("large.png is over 33 MB."), findsOne);
      expect(
        find.text(
          "A message can have at most 10 files, so extra.png "
          "isn't attached.",
        ),
        findsOne,
      );
      expect(t.attached, [...existing, "first.png", "second.png"]);

      await tapPaperclip(tester);
      await tester.pumpAndSettle();
      final photos = tester.widget<ListTile>(
        find.widgetWithText(ListTile, "Photos"),
      );
      expect(photos.enabled, isFalse);
    }, variant: phone);

    for (final scale in [1.0, 3.0]) {
      testWidgets("works above the keyboard at 320 points and $scale text", (
        tester,
      ) async {
        tester.view.physicalSize =
            const Size(320, 640) * tester.view.devicePixelRatio;
        addTearDown(tester.view.reset);
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await pumpComposer(tester);
        await tester.enterText(find.byType(TextField), "My draft");
        tester.view.viewInsets = FakeViewPadding(
          bottom: 280 * tester.view.devicePixelRatio,
        );
        await tester.pump();
        await tapPaperclip(tester);
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        for (final label in labels) {
          final tile = find.widgetWithText(ListTile, label);
          await tester.ensureVisible(tile);
          await tester.pumpAndSettle();
          expect(tile.hitTestable(), findsOne);
          final box = tester.getRect(tile);
          expect(box.height, greaterThanOrEqualTo(44));
          expect(box.bottom, lessThanOrEqualTo(640 - 280));
        }
      }, variant: phone);
    }
  });

  testWidgets(
    "on a desktop, the paperclip opens Files directly",
    (tester) async {
      final t = await pumpComposer(tester, picked: [pickedFile("notes.txt")]);
      await tapPaperclip(tester);
      await drawUntil(tester, () => t.attached.isNotEmpty, what: "the upload");
      expect(t.attached, ["notes.txt"]);
      expect(find.byType(BottomSheet), findsNothing);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets("shows each picked file as a chip while it uploads", (
    tester,
  ) async {
    final t = await pumpComposer(
      tester,
      picked: [pickedFile("notes.txt"), pickedFile("plan.md")],
    );
    final uploaded = Completer<AttachmentView>();
    t.answerAttach = (name, mediaType, data) => uploaded.future;
    await chooseAttachment(tester, "Files");

    expect(find.text("notes.txt"), findsOne);
    expect(find.text("plan.md"), findsOne);
    expect(find.byType(Spinner), findsExactly(2));
    expect(canSend(tester), isFalse);
    // The client uploads one at a time, so the second waits for the first.
    expect(t.attached, ["notes.txt"]);

    // Text doesn't send while a file uploads.
    await tester.enterText(find.byType(TextField), "Here");
    await tester.pump();
    expect(canSend(tester), isFalse);

    uploaded.complete(notes);
    await tester.pump();
    expect(find.byType(Spinner), findsNothing);
    expect(t.attached, ["notes.txt", "plan.md"]);
    expect(canSend(tester), isTrue);

    await tester.tap(find.byTooltip("Remove plan.md"));
    await tester.pump();
    expect(find.text("plan.md"), findsNothing);
    expect(find.text("notes.txt"), findsOne);
  });

  testWidgets("sends its files, with no text", (tester) async {
    final t = await pumpComposer(tester, picked: [pickedFile("notes.txt")]);
    await chooseAttachment(tester, "Files");
    expect(canSend(tester), isTrue);

    await tester.tap(find.byTooltip("Send"));
    await tester.pump();
    expect(
      t.dispatched.last,
      const SendIntent(chat: "a", text: "", attachments: [notes]),
    );
    expect(find.text("notes.txt"), findsNothing);
  });

  testWidgets("a failed upload says why, and holds Send until removed", (
    tester,
  ) async {
    final t = await pumpComposer(tester, picked: [pickedFile("notes.txt")]);
    const full = ErrorView(
      kind: ErrorKind.storageFull,
      message: "This account's storage for files is full.",
    );
    t.answerAttach = (name, mediaType, data) =>
        throw const FailedCallException(error: full);
    await chooseAttachment(tester, "Files");

    expect(find.text(full.message), findsOne);
    expect(canSend(tester), isFalse);

    // Nor does text, so that no file is silently left out.
    await tester.enterText(find.byType(TextField), "Hello");
    await tester.pump();
    expect(canSend(tester), isFalse);

    await tester.tap(find.byTooltip("Remove notes.txt"));
    await tester.pump();
    expect(find.text("notes.txt"), findsNothing);
    await tester.tap(find.byTooltip("Send"));
    expect(t.dispatched.last, const SendIntent(chat: "a", text: "Hello"));
  });

  testWidgets(
    "tries a failed upload again, in its place",
    (tester) async {
      final t = await pumpComposer(
        tester,
        picked: [pickedFile("notes.txt"), pickedFile("plan.md")],
      );
      const lost = ErrorView(kind: ErrorKind.other, message: "Connection lost");
      var fails = true;
      t.answerAttach = (name, mediaType, data) async {
        if (name == "notes.txt" && fails) {
          throw const FailedCallException(error: lost);
        }
        return AttachmentView(
          hash: "hash-$name",
          name: name,
          mediaType: mediaType,
          size: data.length,
        );
      };
      await chooseAttachment(tester, "Files");
      await tester.pump();
      expect(find.text(lost.message), findsOne);
      expect(find.byTooltip("Try plan.md again"), findsNothing);
      for (final label in ["Try notes.txt again", "Remove notes.txt"]) {
        final target = find.byTooltip(label);
        final size = tester.getSize(target);
        expect(size.width, greaterThanOrEqualTo(44), reason: label);
        expect(size.height, greaterThanOrEqualTo(44), reason: label);
        expect(target.hitTestable(at: const Alignment(0.95, 0.95)), findsOne);
      }

      fails = false;
      await tester.tap(find.byTooltip("Try notes.txt again"));
      await tester.pump();
      expect(find.text(lost.message), findsNothing);
      expect(find.byTooltip("Try notes.txt again"), findsNothing);
      expect(t.attached, ["notes.txt", "plan.md", "notes.txt"]);
      expect(canSend(tester), isTrue);

      // In its place, before the file picked after it.
      await tester.tap(find.byTooltip("Send"));
      final send = t.dispatched.last as SendIntent;
      expect(
        [for (final file in send.attachments) file.name],
        ["notes.txt", "plan.md"],
      );
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.iOS,
      TargetPlatform.android,
    }),
  );

  testWidgets("refuses a file over the limit, and an eleventh, by name", (
    tester,
  ) async {
    final tooLarge = XFile.fromData(
      Uint8List(0),
      path: "report.zip",
      length: maxAttachmentBytes() + 1,
    );
    final t = await pumpComposer(
      tester,
      picked: [
        tooLarge,
        for (var i = 1; i <= 11; i++) pickedFile("file$i.txt"),
      ],
    );
    await chooseAttachment(tester, "Files");

    expect(find.text("report.zip is over 33 MB."), findsOne);
    expect(
      find.text(
        "A message can have at most 10 files, so file11.txt isn't attached.",
      ),
      findsOne,
    );
    expect(t.attached, [for (var i = 1; i <= 10; i++) "file$i.txt"]);
  });

  testWidgets("on a desktop, attaches files dropped on its chat", (
    tester,
  ) async {
    final dir = await dropFolder(tester, files: ["notes.txt"], folders: ["b"]);
    final t = TestStore()..signIn();
    t.openChat(const []);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: t.store)),
      ),
    );
    await tester.pumpAndSettle();

    await dragFiles(tester, find.byType(ChatPane));
    expect(find.text("Drop files to attach to your message"), findsOne);

    await dropFiles(tester, ["${dir.path}/notes.txt", "${dir.path}/b"]);
    await untilShown(tester, find.byTooltip("Remove notes.txt"));
    expect(find.text("Drop files to attach to your message"), findsNothing);
    await drawUntil(tester, () => t.attached.isNotEmpty, what: "the upload");
    expect(
      find.text("Only files can be attached, so the folder b isn't attached."),
      findsOne,
    );
    expect(t.attached, ["notes.txt"]);
  }, variant: desktop);

  testWidgets("says when the chosen model can't see an image", (tester) async {
    final t = await pumpComposer(
      tester,
      chat: null,
      picked: [pickedFile("notes.txt"), pickedFile("photo.png")],
    );
    t.store.models.value = models;
    await chooseAttachment(tester, "Files");
    // The default sees images.
    expect(find.text(imageLine), findsNothing);

    t.store.newChatModel.value = "glm-5.3";
    await tester.pump();
    expect(find.text(imageLine), findsOne);
    t.store.newChatModel.value = "deepseek-v4.1-flash";
    await tester.pump();
    expect(find.text(imageLine), findsNothing);

    // The line goes with the image.
    t.store.newChatModel.value = "glm-5.3";
    await tester.pump();
    await tester.tap(find.byTooltip("Remove photo.png"));
    await tester.pump();
    expect(find.text(imageLine), findsNothing);
  });

  testWidgets("says so of a model it doesn't know", (tester) async {
    await pumpComposer(tester, picked: [pickedFile("photo.png")]);
    await chooseAttachment(tester, "Files");
    expect(find.text(imageLine), findsOne);
  });

  testWidgets("a new chat's model is the one the client has it run on", (
    tester,
  ) async {
    final t = await pumpComposer(
      tester,
      chat: null,
      picked: [pickedFile("photo.png")],
    );
    t.store.models.value = models;
    // The settings name a model the server no longer lists, so a new chat
    // runs on the default, which sees images.
    t.store.settings.value = const SettingsView(
      model: "deepseek-v4-1-flash",
      modelFixed: false,
      newChatModel: "deepseek-v4.1-flash",
      mode: ApprovalMode.ask,
      send: sendAsk,
      memory: true,
      about: aboutNothing,
      deposit: CheckingDepositView(),
      earlierDeposits: [],
      verification: unverified,
      version: "lexe.bot 0.1.2",
    );
    await chooseAttachment(tester, "Files");
    expect(find.byTooltip("Model: DeepSeek V4.1 Flash 1214"), findsOne);
    expect(find.text(imageLine), findsNothing);
  });

  testWidgets("takes a rewind's files", (tester) async {
    final t = await pumpComposer(tester);
    t.apply(const ComposerUpdate(chat: "a", text: "", attachments: [notes]));
    await tester.pump();
    expect(find.text("notes.txt"), findsOne);

    await tester.tap(find.byTooltip("Send"));
    expect(
      t.dispatched.last,
      const SendIntent(chat: "a", text: "", attachments: [notes]),
    );
  });

  group("a paste past the core's cap", () {
    /// A paste of `text` by the keyboard, as a desktop's shortcut.
    Future<void> paste(WidgetTester tester, String text) async {
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async => switch (call.method) {
          "Clipboard.getData" => {"text": text},
          "Clipboard.hasStrings" => {"value": true},
          _ => null,
        },
      );
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pump();
    }

    String field(WidgetTester tester) =>
        tester.widget<TextField>(find.byType(TextField)).controller!.text;

    testWidgets("attaches it as a file, and keeps the text", (tester) async {
      final t = await pumpComposer(tester);
      final pasted = <String>[];
      t.answerAttach = (name, mediaType, data) async {
        pasted.add(utf8.decode(data));
        return AttachmentView(
          hash: "hash-$name",
          name: name,
          mediaType: mediaType,
          size: data.length,
        );
      };
      await tester.enterText(find.byType(TextField), "Here:");
      final long = "a" * 100000;

      await paste(tester, long);
      expect(field(tester), "Here:");
      expect(find.text("Pasted text.txt"), findsOne);
      expect(pasted, [long]);

      await paste(tester, long);
      expect(field(tester), "Here:");
      expect(find.text("Pasted text 2.txt"), findsOne);

      // Under it, a paste is text.
      await paste(tester, "a" * 99000);
      expect(field(tester), "Here:${"a" * 99000}");
      expect(t.attached, ["Pasted text.txt", "Pasted text 2.txt"]);
    }, variant: desktop);

    testWidgets("attaches one by a phone's keyboard too", (tester) async {
      final t = await pumpComposer(tester);
      await tester.enterText(find.byType(TextField), "Here:");
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: "Here:${"a" * 100000}",
          selection: const TextSelection.collapsed(offset: 100005),
        ),
      );
      await tester.pump();
      expect(field(tester), "Here:");
      expect(t.attached, ["Pasted text.txt"]);
    });

    testWidgets("keeps out one it can't attach, saying why", (tester) async {
      final t = await pumpComposer(
        tester,
        picked: [for (var i = 1; i <= 10; i++) pickedFile("file$i.txt")],
      );
      await tester.enterText(find.byType(TextField), "Here:");

      // Larger than a file can be.
      await paste(tester, "a" * (maxAttachmentBytes() + 1));
      await tester.pump();
      expect(field(tester), "Here:");
      expect(find.text("Pasted text.txt is over 33 MB."), findsOne);
      expect(t.attached, isEmpty);

      // With the most files a message carries.
      await tapPaperclip(tester);
      await tester.showKeyboard(find.byType(TextField));
      await paste(tester, "a" * 100000);
      await tester.pump();
      expect(field(tester), "Here:");
      expect(
        find.text(
          "A message can have at most 10 files, so Pasted text.txt isn't "
          "attached.",
        ),
        findsOne,
      );
      expect(t.attached, [for (var i = 1; i <= 10; i++) "file$i.txt"]);
    }, variant: desktop);

    testWidgets("lets a character typed past it in, for Send to refuse", (
      tester,
    ) async {
      final t = await pumpComposer(tester);
      final full = "a" * 100000;
      await tester.enterText(find.byType(TextField), full);
      await tester.enterText(find.byType(TextField), "${full}b");
      expect(field(tester), "${full}b");
      expect(t.attached, isEmpty);
    });
  });

  testWidgets(
    "shows the chat title and a full rename target at large text",
    (tester) async {
      await width_test.phone(tester);
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final t = TestStore()..signIn();
      const chat = ChatView(
        id: "a",
        home: "cloud",
        title: "A garden plan",
        run: RunView.idle,
        modelQuiet: false,
        pending: false,
        held: false,
        browser: false,
        level: PrivacyLevelView.tee,
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: Align(
              alignment: Alignment.topCenter,
              child: ChatHeader(
                store: t.store,
                chat: chat,
                leading: const BackButton(),
              ),
            ),
          ),
        ),
      );
      final title = tester.renderObject<RenderParagraph>(find.text(chat.title));
      expect(title.didExceedMaxLines, isFalse);
      final size = tester.getSize(find.byTooltip("Rename chat"));
      expect(size.width, greaterThanOrEqualTo(44));
      expect(size.height, greaterThanOrEqualTo(44));
      expect(tester.takeException(), isNull);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.iOS,
      TargetPlatform.android,
    }),
  );

  testWidgets(
    "leaves space between Files and the keyboard",
    (tester) async {
      const height = 874.0;
      const inset = 320.0;
      await width_test.phone(tester, size: const Size(402, height));
      await pumpComposer(tester);
      await tester.showKeyboard(find.byType(TextField));
      tester.view.viewInsets = const FakeViewPadding(bottom: inset);
      await tester.tap(find.byTooltip("Attach files"));
      await tester.pumpAndSettle();
      final files = find.widgetWithText(ListTile, "Files");
      expect(height - inset - tester.getBottomLeft(files).dy, Space.s200);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  group("its model picker", () {
    for (final platform in [TargetPlatform.iOS, TargetPlatform.android]) {
      for (final (width, scale, name, stacked) in [
        (402.0, 3.12, "DeepSeek V4.1 Flash 1214", true),
        (320.0, 1.0, "DeepSeek V4.1 Flash 1214", true),
        (390.0, 1.0, "Bay Pro", false),
        (390.0, 1.0, "DeepSeek V4.1 Flash 1214", false),
        (390.0, 1.0, "DeepSeek V4.1 Flash 1214 Extended Context", false),
      ]) {
        testWidgets(
          "fits $name and effort on $platform at $width and $scale",
          (tester) async {
            await width_test.phone(
              tester,
              size: Size(width, width == 390 ? 844 : 874),
            );
            tester.platformDispatcher.textScaleFactorTestValue = scale;
            addTearDown(
              tester.platformDispatcher.clearTextScaleFactorTestValue,
            );
            final semantics = tester.ensureSemantics();
            final t = await pumpComposer(tester, chat: null);
            t.signIn();
            t.apply(
              ModelsUpdate(
                models: [
                  ModelView(
                    id: models.first.id,
                    name: name,
                    default_: true,
                    seesImages: true,
                    level: PrivacyLevelView.tee,
                    efforts: const ["low", "high"],
                  ),
                ],
              ),
            );
            t.apply(SettingsUpdate(settings: settingsNaming(models.first.id)));
            await tester.pump();

            final picker = find.byTooltip("Model: $name");
            final effort = find.byType(EffortPicker);
            final text = tester.renderObject<RenderParagraph>(find.text(name));
            expect(text.maxLines, stacked ? 2 : 1);
            final lines = text
                .getBoxesForSelection(
                  TextSelection(baseOffset: 0, extentOffset: name.length),
                )
                .map((box) => box.top)
                .toSet();
            expect(lines, hasLength(scale == 1 ? 1 : 2));
            if (name.endsWith("Extended Context")) {
              const useful = "DeepSeek V4.1 Flash";
              expect(text.didExceedMaxLines, isTrue);
              expect(
                text.getBoxesForSelection(
                  const TextSelection(
                    baseOffset: useful.length - 1,
                    extentOffset: useful.length,
                  ),
                ),
                isNotEmpty,
              );
            } else if (scale == 1) {
              expect(text.didExceedMaxLines, isFalse);
            }
            expect(tester.getSize(picker).height, greaterThanOrEqualTo(48));
            expect(find.bySemanticsLabel("Model: $name"), findsOne);
            semantics.dispose();
            if (stacked) {
              final gap =
                  tester.getTopLeft(find.text("Default")).dy -
                  tester.getBottomLeft(find.text(name)).dy;
              expect(gap, inInclusiveRange(0, Space.s200));
              expect(
                tester.getTopLeft(effort).dy,
                greaterThanOrEqualTo(tester.getBottomLeft(picker).dy),
              );
            } else {
              expect(tester.getCenter(effort).dy, tester.getCenter(picker).dy);
              expect(
                tester.getTopLeft(effort).dx,
                greaterThanOrEqualTo(tester.getTopRight(picker).dx),
              );
            }
            expect(tester.takeException(), isNull);
          },
          variant: TargetPlatformVariant({platform}),
        );
      }
    }

    testWidgets("is in its bar, under the field, not in the chat's header", (
      tester,
    ) async {
      final t = TestStore()..signIn();
      t.apply(const ModelsUpdate(models: models));
      t.openChat(const []);
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: ChatPane(store: t.store)),
        ),
      );
      await tester.pumpAndSettle();

      expect(
        find.descendant(
          of: find.byType(ChatHeader),
          matching: find.byType(ModelPicker),
        ),
        findsNothing,
      );
      final picker = find.descendant(
        of: find.byType(Composer),
        matching: find.byType(ModelPicker),
      );
      expect(picker, findsOne);
      expect(find.byTooltip("Model: DeepSeek V4.1 Flash 1214"), findsOne);
      // After Attach, before Send, in the row under the field.
      final at = tester.getRect(picker);
      expect(
        at.top,
        greaterThanOrEqualTo(tester.getRect(find.byType(TextField)).bottom),
      );
      expect(
        at.left,
        greaterThanOrEqualTo(
          tester.getRect(find.byTooltip("Attach files")).right,
        ),
      );
      expect(
        at.right,
        lessThanOrEqualTo(tester.getRect(find.byTooltip("Send")).left),
      );
    });

    testWidgets("locks a new chat's models as the selected home sends them", (
      tester,
    ) async {
      final t = await pumpComposer(tester, chat: null);
      t.signIn();
      t.store.models.value = models;
      // The locks with the laptop, or else Cloud, picked for new chats.
      Future<List<PrivacyLevelView>> locks({required bool laptop}) {
        t.apply(
          HomesUpdate(
            homes: [
              homeAt(HomeKind.cloud, PrivacyLevelView.tee, selected: !laptop),
              homeAt(
                HomeKind.machine,
                PrivacyLevelView.unchecked,
                selected: laptop,
              ),
            ],
          ),
        );
        return pickerLocks(tester);
      }

      expect(await locks(laptop: true), [
        PrivacyLevelView.unchecked,
        PrivacyLevelView.unchecked,
      ]);
      expect(await locks(laptop: false), [
        PrivacyLevelView.tee,
        PrivacyLevelView.tee,
      ]);
    });

    testWidgets("locks a chat's models from its own home and level, and none "
        "while the store has another chat open", (tester) async {
      final t = await pumpComposer(tester);
      t.signIn();
      t.store.models.value = models;
      t.apply(
        HomesUpdate(
          homes: [
            homeAt(HomeKind.cloud, PrivacyLevelView.tee),
            homeAt(HomeKind.machine, PrivacyLevelView.tee),
          ],
        ),
      );
      Future<List<PrivacyLevelView>> locks(ChatView open) {
        t.apply(ChatUpdate(chat: open));
        return pickerLocks(tester);
      }

      // Chat a went unchecked, though its home checks now.
      expect(await locks(chatAt(PrivacyLevelView.unchecked)), [
        PrivacyLevelView.unchecked,
        PrivacyLevelView.unchecked,
      ]);
      // Another chat, whose home and level aren't this composer's.
      final other = ChatView(
        id: "b",
        home: "laptop",
        title: "Another",
        run: RunView.idle,
        modelQuiet: false,
        pending: false,
        held: true,
        browser: false,
        level: PrivacyLevelView.tee,
      );
      expect(await locks(other), isEmpty);
    });

    testWidgets("sets the model a new chat's first send carries, and no "
        "more", (tester) async {
      final t = await pumpComposer(tester, chat: null);
      t.store.models.value = models;
      await tester.pump();
      await pickModel(tester, "GLM 5.3");
      expect(find.byTooltip("Model: GLM 5.3"), findsOne);

      await tester.enterText(find.byType(TextField), "Hello");
      await tester.pump();
      await tester.tap(find.byTooltip("Send"));
      await tester.pump();
      expect(t.dispatched.whereType<SendIntent>(), [
        const SendIntent(text: "Hello", model: "glm-5.3"),
      ]);
      expect(t.store.newChatModel.value, isNull);
    });

    testWidgets("after a new chat's first send, shows the settings' model", (
      tester,
    ) async {
      final t = await pumpComposer(tester, chat: null);
      t.store.models.value = models;
      t.apply(SettingsUpdate(settings: settingsNaming(null)));
      await tester.pump();
      await pickModel(tester, "GLM 5.3");
      await tester.enterText(find.byType(TextField), "Hello");
      await tester.pump();
      await tester.tap(find.byTooltip("Send"));
      await tester.pump();

      // Settings, here or on another device, name another model since.
      t.apply(SettingsUpdate(settings: settingsNaming("deepseek-v4.1-flash")));
      await tester.pump();
      expect(find.byTooltip("Model: DeepSeek V4.1 Flash 1214"), findsOne);
    });

    testWidgets("for a new chat, sets the settings' too, the rest as they "
        "are", (tester) async {
      final t = await pumpComposer(tester, chat: null);
      t.store.models.value = models;
      t.store.settings.value = settingsNaming(null);
      await tester.pump();
      await pickModel(tester, "GLM 5.3");
      expect(t.dispatched, [
        const SetSettingsIntent(
          model: "glm-5.3",
          modelFixed: false,
          mode: ApprovalMode.auto,
          send: SendMode.ask,
          memory: false,
        ),
      ]);
      // It shows at once, before the settings come back.
      expect(find.byTooltip("Model: GLM 5.3"), findsOne);
    });

    testWidgets("writes nothing that the settings name already", (
      tester,
    ) async {
      final t = await pumpComposer(tester, chat: null);
      t.store.models.value = models;
      t.store.settings.value = settingsNaming("glm-5.3");
      await tester.pump();
      await pickModel(tester, "GLM 5.3");
      expect(t.dispatched, isEmpty);
    });

    testWidgets("for a new chat, is its alone while the settings fix their "
        "model", (tester) async {
      final t = await pumpComposer(tester, chat: null);
      t.store.models.value = models;
      t.store.settings.value = settingsNaming(null, fixed: true);
      await tester.pump();
      await pickModel(tester, "GLM 5.3");
      expect(t.dispatched, isEmpty);
      expect(find.byTooltip("Model: GLM 5.3"), findsOne);

      await tester.enterText(find.byType(TextField), "Hello");
      await tester.pump();
      await tester.tap(find.byTooltip("Send"));
      await tester.pump();
      expect(t.dispatched.whereType<SetSettingsIntent>(), isEmpty);
      expect(t.dispatched.whereType<SendIntent>(), [
        const SendIntent(text: "Hello", model: "glm-5.3", namesEffort: true),
      ]);
    });

    testWidgets("a detour to an existing chat keeps the draft and its model", (
      tester,
    ) async {
      final t = TestStore()..signIn();
      t.store.models.value = models;
      t.store.settings.value = settingsNaming(
        "deepseek-v4.1-flash",
        fixed: true,
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: ChatPane(store: t.store)),
        ),
      );
      await pickModel(tester, "GLM 5.3");
      await tester.enterText(find.byType(TextField), "My draft");
      await tester.pump();
      t.openChat(const []);
      await settle(tester);
      expect(find.text("My draft"), findsNothing);
      t.apply(const ChatUpdate());
      await settle(tester);
      expect(find.text("My draft"), findsOneWidget);
      expect(find.byTooltip("Model: GLM 5.3"), findsOneWidget);
      await tester.tap(find.byTooltip("Send"));
      await tester.pump();
      expect(t.dispatched.whereType<SendIntent>(), [
        const SendIntent(text: "My draft", model: "glm-5.3", namesEffort: true),
      ]);
      expect(t.store.newChatModel.value, isNull);
      expect(t.store.defaultModel, "deepseek-v4.1-flash");
    });

    testWidgets("is a new chat's alone until the settings come", (
      tester,
    ) async {
      final t = await pumpComposer(tester, chat: null);
      t.store.models.value = models;
      await tester.pump();
      await pickModel(tester, "GLM 5.3");
      expect(t.dispatched, isEmpty);
      expect(find.byTooltip("Model: GLM 5.3"), findsOne);
    });

    testWidgets("for a new chat, is then the settings' model for new chats, "
        "on the fake", (tester) async {
      // All of Settings, built.
      tester.view.physicalSize =
          const Size(800, 3000) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      // The fake starts outside the test's fake clock, which would hold its
      // replies.
      final store = await tester.runAsync(() async {
        final store = startFake("signed_in");
        await until(
          () => store.models.value.isNotEmpty && store.settings.value != null,
        );
        return store;
      });
      expect(store!.settings.value!.model, isNot("glm-5.3"));
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: Composer(store: store, chat: null, run: null)),
        ),
      );
      await pickModel(tester, "GLM 5.3");
      await waitForSettings(
        tester,
        store,
        (settings) => settings.model == "glm-5.3",
      );

      await tester.pumpWidget(
        AppearanceScope(
          appearance: Appearance(ThemeMode.system),
          child: MaterialApp(
            theme: LxTheme.light(),
            home: SettingsPage(store: store, onChat: (_) {}),
          ),
        ),
      );
      await tester.pumpAndSettle();
      // Settings goes on following the last pick.
      final menu = find.byType(DropdownButton<String>);
      expect(
        find.descendant(of: menu, matching: find.text("Last used")),
        findsOne,
      );
    });

    testWidgets("sets an open chat's model, and leaves the settings alone", (
      tester,
    ) async {
      final t = await pumpComposer(tester);
      t.store.models.value = models;
      t.store.settings.value = settingsNaming(null);
      await tester.pump();
      await pickModel(tester, "GLM 5.3");
      expect(t.dispatched, [const SetModelIntent(chat: "a", model: "glm-5.3")]);
    });

    testWidgets("is off while the client offers no models", (tester) async {
      await pumpComposer(tester);
      final button = find.descendant(
        of: find.byType(ModelPicker),
        matching: find.byType(TextButton),
      );
      expect(tester.widget<TextButton>(button).onPressed, isNull);
      expect(find.byTooltip("Model: Default model"), findsOne);
    });

    testWidgets("says its model to a screen reader", (tester) async {
      final semantics = tester.ensureSemantics();
      final t = await pumpComposer(tester);
      t.store.models.value = models;
      await tester.pump();
      expect(
        find.bySemanticsLabel("Model: DeepSeek V4.1 Flash 1214"),
        findsOne,
      );
      semantics.dispose();
    });

    testWidgets("is followed by the line under an image", (tester) async {
      final t = await pumpComposer(
        tester,
        chat: null,
        picked: [pickedFile("photo.png")],
      );
      t.store.models.value = models;
      await chooseAttachment(tester, "Files");
      expect(find.text(imageLine), findsNothing);

      await pickModel(tester, "GLM 5.3");
      expect(find.text(imageLine), findsOne);
      await pickModel(tester, "DeepSeek V4.1 Flash 1214");
      expect(find.text(imageLine), findsNothing);
    });

    testWidgets("on a desktop, leaves the field focused after a pick", (
      tester,
    ) async {
      final t = await pumpComposer(tester);
      t.store.models.value = models;
      await tester.tap(find.byType(TextField), kind: PointerDeviceKind.mouse);
      await tester.pump();
      final field = tester
          .state<ComposerState>(find.byType(Composer))
          .focusNode;
      expect(field.hasFocus, isTrue);

      await pickModel(tester, "GLM 5.3", kind: PointerDeviceKind.mouse);
      expect(t.dispatched.whereType<SetModelIntent>(), [
        const SetModelIntent(chat: "a", model: "glm-5.3"),
      ]);
      expect(field.hasFocus, isTrue);
    }, variant: desktop);

    testWidgets("closes an open context menu as its menu opens", (
      tester,
    ) async {
      final t = await pumpComposer(tester);
      t.store.models.value = models;
      await tester.pump();
      // As a message's selection shows its menu, which a click outside it
      // leaves open.
      final contextMenu = ContextMenuController()
        ..show(
          context: tester.element(find.byType(Composer)),
          contextMenuBuilder: (_) => const Align(
            alignment: Alignment.topLeft,
            child: Text("A message's context menu"),
          ),
        );
      await tester.pump();
      expect(find.text("A message's context menu"), findsOne);

      await tester.tap(find.byType(ModelPicker));
      await settle(tester);
      expect(contextMenu.isShown, isFalse);
      expect(find.text("A message's context menu"), findsNothing);
      // Its models, and how their prices work.
      expect(find.byType(MenuItemButton), findsNWidgets(3));
    });

    // A phone of 360 by 640 with its keyboard up, as the composer's field
    // brings it.
    for (final (what, name) in [
      ("the fixtures' longest name", "DeepSeek V4.1 Flash (1017)"),
      ("a name of 60 characters", sixty),
    ]) {
      testWidgets("fits a small phone over its keyboard, with $what", (
        tester,
      ) async {
        tester.view.physicalSize =
            const Size(360, 640) * tester.view.devicePixelRatio;
        addTearDown(tester.view.reset);
        final t = TestStore()..signIn();
        t.apply(
          HomesUpdate(
            homes: cloudIn(const OnlineHomeState(computer: ComputerView.ready)),
          ),
        );
        t.apply(
          ModelsUpdate(
            models: [
              ModelView(
                id: "long",
                name: name,
                default_: true,
                relativeCost: 1,
                price: price,
                seesImages: false,
                level: PrivacyLevelView.tee,
              ),
              ...models.skip(1),
            ],
          ),
        );
        await tester.pumpWidget(LexeBotApp(store: t.store));
        await tester.pump();
        await tester.tap(find.widgetWithText(ChatTile, "Look at my notes"));
        t.openChat([userBlock("1", "Look at my notes")]);
        await settle(tester);
        tester.view.viewInsets = FakeViewPadding(
          bottom: 280 * tester.view.devicePixelRatio,
        );
        await settle(tester);

        // The name is cut short: Send stays whole, and the chat still shows.
        expect(tester.takeException(), isNull);
        expect(find.byTooltip("Model: $name"), findsOne);
        expect(tester.getRect(find.byTooltip("Send")).right, lessThan(360));
        expect(
          tester.getSize(find.byType(BlockListView)).height,
          greaterThan(100),
        );

        // The menu opens upward from the picker, clear of the screen's edges.
        await tester.tap(find.byType(ModelPicker));
        await settle(tester);
        expect(tester.takeException(), isNull);
        final picker = tester.getRect(find.byType(ModelPicker));
        expect(find.byType(MenuItemButton), findsNWidgets(3));
        // Its panel, which scrolls what it has no room for.
        final menu = tester.getRect(
          find
              .ancestor(
                of: find.byType(PickCaption),
                matching: find.byType(Material),
              )
              .first,
        );
        expect(menu.top, greaterThan(0));
        expect(menu.bottom, lessThanOrEqualTo(picker.top));
        expect(menu.left, greaterThanOrEqualTo(picker.left));
        expect(menu.right, lessThanOrEqualTo(360 - Space.s200));
      });
    }
  });

  testWidgets("shows a picture as a tile, which its button removes", (
    tester,
  ) async {
    final t = await pumpComposer(
      tester,
      picked: [
        XFile.fromData(png, path: "dot.png", mimeType: "image/png"),
        pickedFile("notes.txt"),
      ],
    );
    await chooseAttachment(tester, "Files");
    expect(find.byTooltip("Remove dot.png"), findsOne);
    expect(find.text("dot.png"), findsNothing);
    expect(find.text("notes.txt"), findsOne);
    // No model is listed, so the note shows under the picture, and goes
    // with it.
    expect(find.text(imageLine), findsOne);

    await tester.tap(find.byTooltip("Remove dot.png"));
    await tester.pump();
    expect(find.byTooltip("Remove dot.png"), findsNothing);
    expect(find.text(imageLine), findsNothing);
    expect(
      [for (final file in t.store.files("a").value) file.name],
      ["notes.txt"],
    );
  });

  testWidgets("grows to ten lines, then scrolls", (tester) async {
    await pumpComposer(tester);
    double height() => tester.getSize(find.byType(TextField)).height;
    final lines = [for (var i = 1; i <= 100; i++) "line $i"];
    await tester.enterText(find.byType(TextField), lines.take(5).join("\n"));
    await tester.pump();
    final five = height();
    await tester.enterText(find.byType(TextField), lines.take(10).join("\n"));
    await tester.pump();
    final ten = height();
    expect(ten, greaterThan(five));
    await tester.enterText(find.byType(TextField), lines.join("\n"));
    await tester.pump();
    expect(height(), ten);
  });
}
