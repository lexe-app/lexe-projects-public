// The pictures a message carries: each drawn small where its chip would be,
// its chip if its bytes can't be had, and a button that opens the viewer,
// which moves among the message's pictures and gives the focus back.

import 'dart:async' show Completer, unawaited;
import 'dart:io' show Directory, File;
import 'dart:typed_data' show Uint8List;
import 'dart:ui' as ui;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AttachmentView,
        Block,
        ChatUpdate,
        ChatsUpdate,
        PendingSendBlockContent,
        SessionUpdate,
        SignedOutSessionView,
        UserBlockContent,
        ViewingIntent;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/viewer.dart' show PictureViewer;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/attached.dart'
    show AttachedImage, MessagePictures;
import 'package:lexe_bot/widget/blocks.dart' show FileChip;
import 'package:lexe_bot/widget/composer.dart' show Composer;

import 'block_list_test.dart' show pumpList;
import 'fake.dart' show TestSaver, drawUntil, untilShown;
import 'fixtures.dart';

/// An attachment `name` of `mediaType`, with hash `hash-<name>`.
AttachmentView attachment(String name, {String mediaType = "image/png"}) =>
    AttachmentView(
      hash: "hash-$name",
      name: name,
      mediaType: mediaType,
      size: 2048,
    );

/// The user's message carrying `files`.
Block carrying(List<AttachmentView> files, {String text = ""}) => Block(
  key: "1",
  at: 1,
  content: UserBlockContent(
    node: "node-1",
    text: text,
    shown: const [],
    attachments: files,
    mine: true,
    continues: false,
  ),
);

/// A PNG of `width` by `height` pixels in one colour.
Future<Uint8List> drawnPng(WidgetTester tester, int width, int height) async {
  final png = await tester.runAsync(() async {
    final recorder = ui.PictureRecorder();
    Canvas(recorder).drawColor(const Color(0xFF3366CC), BlendMode.src);
    final image = await recorder.endRecording().toImage(width, height);
    final data = await image.toByteData(format: ui.ImageByteFormat.png);
    image.dispose();
    return data!.buffer.asUint8List();
  });
  return png!;
}

/// A store whose pictures are `pictures`, by name; any other can't be had.
TestStore serving(Map<String, Uint8List> pictures) =>
    TestStore()
      ..answerDownload = (hash) async =>
          pictures[hash.replaceFirst("hash-", "")] ??
          (throw const FormatException("No such picture"));

/// `png`'s header, which the core's check passes, then picture data that no
/// decoder reads: 4 bytes that aren't zlib's, and a CRC that doesn't match.
Uint8List garbled(Uint8List png) => Uint8List.fromList([
  ...Uint8List.sublistView(png, 0, 33),
  ...[0, 0, 0, 4, ..."IDAT".codeUnits, 1, 2, 3, 4, 0, 0, 0, 0],
  ...[0, 0, 0, 0, ..."IEND".codeUnits, 0xAE, 0x42, 0x60, 0x82],
]);

/// The thumbnail of picture `name`.
Finder thumbnail(String name) => find.bySemanticsLabel("Picture $name");

/// The focus of the thumbnail of picture `name`.
FocusNode focusOf(WidgetTester tester, String name) => tester
    .widget<InkWell>(
      find.descendant(of: thumbnail(name), matching: find.byType(InkWell)),
    )
    .focusNode!;

/// Draws the viewer's open, close or move.
Future<void> settle(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 400));
}

/// Opens the viewer at picture `name` with a tap.
Future<void> open(WidgetTester tester, String name) async {
  await tester.tap(thumbnail(name));
  await settle(tester);
}

class _Binding extends AutomatedTestWidgetsFlutterBinding {
  // Probe the requested size on a large square to distinguish a thumbnail
  // from a viewer decode even for the same tiny test file.
  final List<int?> widths = [];
  int get decodes => this.widths.length;

  @override
  Future<ui.Codec> instantiateImageCodecWithSize(
    ui.ImmutableBuffer buffer, {
    ui.TargetImageSizeCallback? getTargetSize,
  }) {
    this.widths.add(getTargetSize?.call(8192, 8192).width);
    return super.instantiateImageCodecWithSize(
      buffer,
      getTargetSize: getTargetSize,
    );
  }
}

void main() {
  final binding = _Binding();

  testWidgets("an attached preview and a sent picture keep the upload even "
      "when another picture replaces its file", (tester) async {
    final png = await drawnPng(tester, 60, 40);
    final other = await drawnPng(tester, 40, 60);
    final dir = Directory.systemTemp.createTempSync();
    addTearDown(() => dir.deleteSync(recursive: true));
    final file = File("${dir.path}/a.png")..writeAsBytesSync(png);
    final saver = TestSaver(keeps: false);
    final t = TestStore(saver: saver)..answerDownload = (_) async => png;
    final store = t.store;
    await store.attach(
      "draft",
      name: "a.png",
      size: png.length,
      mediaType: "image/png",
      read: () async => file.readAsBytesSync(),
    );
    file.writeAsBytesSync(other);
    final preview = store.files("draft").value.single;
    expect(preview.read, isNull);
    expect(await store.composerPicture(preview), png);
    store.clearFiles("draft");
    final sent = await store.attachedPicture(attachment("a.png"));
    expect(sent, png);
    expect(() => sent[0] = 0, throwsUnsupportedError);
    expect(t.downloaded, isEmpty);

    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([attachment("a.png")]),
      ],
    );
    await open(tester, "a.png");
    await tester.tap(find.byTooltip("Share"));
    await drawUntil(
      tester,
      () => saver.handedOver.isNotEmpty,
      what: "the share",
    );
    expect(File(saver.handedOver.single).readAsBytesSync(), png);
    expect(saver.suggested, ["a.png"]);
    expect(t.downloaded, isEmpty);

    // The oldest picture now needs a verified download.
    for (var i = 0; i < 64; i++) {
      await store.attach(
        "draft",
        name: "$i.png",
        size: other.length,
        mediaType: "image/png",
        read: () async => other,
      );
      store.clearFiles("draft");
    }
    expect(await store.attachedPicture(attachment("a.png")), png);
    expect(t.downloaded, ["hash-a.png"]);
  });

  testWidgets("the upload cache evicts by byte size below 64 pictures", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    final data = Uint8List(4 << 20)..setAll(0, png);
    final t = serving({"0.png": data});
    for (var i = 0; i < 9; i++) {
      await t.store.attach(
        "draft",
        name: "$i.png",
        size: data.length,
        mediaType: "image/png",
        read: () async => data,
      );
      t.store.clearFiles("draft");
    }
    for (final name in ["0.png", "1.png"]) {
      final bytes = await t.store.attachedPicture(attachment(name));
      expect(bytes.length, data.length);
    }
    expect(t.downloaded, ["hash-0.png"]);
  });

  testWidgets("signing out releases uploads, even a late one", (tester) async {
    final png = await drawnPng(tester, 60, 40);
    final t = serving({"a.png": png, "b.png": png})..signIn();
    Future<void> upload(String name) => t.store.attach(
      "draft",
      name: name,
      size: png.length,
      mediaType: "image/png",
      read: () async => png,
    );
    await upload("a.png");
    final pending = Completer<AttachmentView>();
    t.answerAttach = (_, _, _) => pending.future;
    final lateUpload = upload("b.png");
    await tester.pump();
    expect(t.attached, ["a.png", "b.png"]);
    t.apply(
      const SessionUpdate(
        session: SignedOutSessionView(signUpUnfinished: false),
      ),
    );
    pending.complete(attachment("b.png"));
    await lateUpload;
    for (final name in ["a.png", "b.png"]) {
      await t.store.attachedPicture(attachment(name));
    }
    expect(t.downloaded, ["hash-a.png", "hash-b.png"]);
  });

  testWidgets("a new account starts immediately and skips old queued reads", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    final pending = Completer<Uint8List>();
    final t = TestStore()
      ..answerDownload = (hash) =>
          hash == "hash-a.png" ? pending.future : Future.value(png);
    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([attachment("a.png"), attachment("b.png")]),
      ],
    );
    await tester.pump();
    final old = t.store.attached;
    expect(t.downloaded, ["hash-a.png"]);
    expect(old.thumbnails.pendingCount, 2);
    t.apply(
      const SessionUpdate(
        session: SignedOutSessionView(signUpUnfinished: false),
      ),
    );
    await tester.pumpWidget(const SizedBox.shrink());
    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([attachment("c.png")]),
      ],
    );
    final current = t.store.attached;
    await drawUntil(
      tester,
      () => current.thumbnails.cache.currentSize == 1,
      what: "the new account's picture",
    );
    pending.completeError(const FormatException("Gone"));
    await settle(tester);
    expect(t.downloaded, ["hash-a.png", "hash-c.png"]);
    expect(old.thumbnails.pendingCount, 0);
    expect(old.thumbnails.cache.currentSize, 0);
    await tester.pumpWidget(const SizedBox.shrink());
    t.store.close();
    expect(current.thumbnails.cache.currentSize, 0);
    expect(current.thumbnails.cache.liveImageCount, 0);
  });

  test("a cropped panorama has a bounded decode in either orientation", () {
    final image = AttachedImage(
      id: "p",
      px: 720,
      fill: true,
      bytes: () async => Uint8List(0),
      thumbnails: TestStore().store.thumbnails,
    );
    final wide = image.targetSize(16000, 2400);
    final tall = image.targetSize(2400, 16000);
    expect(wide.width! * wide.height!, lessThanOrEqualTo(1 << 20));
    expect(wide.width! / wide.height!, closeTo(16000 / 2400, 0.02));
    expect((tall.width, tall.height), (wide.height, wide.width));
    expect(image.targetSize(240, 120).width, isNull);
  });

  testWidgets("a PNG declared APNG draws even alongside the same hash "
      "declared as JPEG", (tester) async {
    final png = await drawnPng(tester, 60, 40);
    final t = serving({"p": png});
    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([
          const AttachmentView(
            hash: "hash-p",
            name: "p.apng",
            mediaType: "image/apng",
            size: 2048,
          ),
          const AttachmentView(
            hash: "hash-p",
            name: "p.jpg",
            mediaType: "image/jpeg",
            size: 2048,
          ),
          attachment("c.png"),
        ]),
      ],
    );
    await drawUntil(
      tester,
      () => find.byType(FileChip).evaluate().length == 2,
      what: "the two chips",
    );
    expect(t.store.thumbnails.pendingCount, 0);
    expect(t.store.thumbnails.cache.currentSize, 1);
    await open(tester, "p.apng");
    expect(find.text("p.apng"), findsOne);
    expect(find.textContaining(" of "), findsNothing);
  });

  testWidgets("when the selected thumbnail fails the next takes its place", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    final pending = Completer<Uint8List>();
    final t = TestStore()
      ..answerDownload = (hash) =>
          hash == "hash-b.png" ? pending.future : Future.value(png);
    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([
          attachment("a.png"),
          attachment("b.png"),
          attachment("c.png"),
        ]),
      ],
    );
    await drawUntil(
      tester,
      () => t.downloaded.contains("hash-b.png"),
      what: "the second thumbnail",
    );
    focusOf(tester, "b.png").requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(find.text("2 of 3"), findsOne);
    pending.completeError(const FormatException("Gone"));
    await untilShown(tester, find.text("2 of 2"));
    expect(find.text("c.png"), findsOne);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(focusOf(tester, "c.png").hasFocus, isTrue);
  });

  testWidgets("losing the only thumbnail dismisses the viewer", (tester) async {
    final pending = Completer<Uint8List>();
    final t = TestStore()..answerDownload = (_) => pending.future;
    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([attachment("a.png")]),
      ],
    );
    await open(tester, "a.png");
    expect(find.byType(PictureViewer), findsOne);
    pending.completeError(const FormatException("Gone"));
    await tester.pumpAndSettle();
    expect(find.byType(PictureViewer), findsNothing);
    expect(find.widgetWithText(FileChip, "a.png"), findsOne);
  });

  for (final late in [false, true]) {
    testWidgets("deleting the open chat drops the viewer "
        "${late ? "before the original arrives" : "under another dialog"}", (
      tester,
    ) async {
      final png = await drawnPng(tester, 60, 40);
      final original = Completer<Uint8List>();
      var reads = 0;
      final t = TestStore()
        ..answerDownload = (_) =>
            ++reads == 1 ? Future.value(png) : original.future;
      await pumpList(
        tester,
        store: t,
        blocks: [
          carrying([attachment("a.png")]),
        ],
      );
      await drawUntil(tester, () => t.store.thumbnails.cache.currentSize == 1);
      final thumbnailWidth = binding.widths.last;
      if (!late) original.complete(png);
      await open(tester, "a.png");
      final viewer = find.byType(PictureViewer);
      final gallery = tester.widget<PictureViewer>(viewer);
      expect(gallery.bytes, hasLength(1));
      expect(reads, 2);
      unawaited(
        showDialog<void>(
          context: tester.element(viewer),
          builder: (context) => AlertDialog(
            title: const Text("Keep open"),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: const Text("Dismiss"),
              ),
            ],
          ),
        ),
      );
      await settle(tester);
      final before = binding.decodes;
      t.apply(const ChatsUpdate(chats: []));
      // The chat list alone invalidates the download, even before a frame.
      if (late) original.complete(png);
      await settle(tester);
      expect(viewer, findsNothing);
      expect(gallery.bytes, isEmpty);
      expect(find.text("Keep open"), findsOne);
      expect(t.store.chat.value?.id, "a");
      expect(t.store.blocks.keys, isEmpty);
      expect(find.byType(MessagePictures, skipOffstage: false), findsNothing);
      t.apply(const ChatUpdate(chat: null));
      await tester.tap(find.text("Dismiss"));
      await settle(tester);
      await drawUntil(tester, () => t.store.thumbnails.pendingCount == 0);
      final evidence =
          "Reads $reads, thumbnail width $thumbnailWidth, "
          "decode widths since deletion ${binding.widths.skip(before).toList()}";
      if (late) expect(binding.decodes, before, reason: evidence);
      expect(reads, 2, reason: evidence);
      expect(find.byTooltip("Share"), findsNothing);
      expect(gallery.bytes, isEmpty);
      expect(t.store.thumbnails.cache.currentSize, 0);
    });
  }

  testWidgets("a surviving subscriber keeps the deleted row's download", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    final pending = Completer<Uint8List>();
    final t = TestStore()..answerDownload = (_) => pending.future;
    final file = attachment("a.png");
    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([file]),
      ],
    );
    await tester.pump();
    expect(t.downloaded, [file.hash]);

    // A second view of this attachment subscribes to the same thumbnail.
    final stream = AttachedImage(
      id: file,
      px: (MessagePictures.lone * tester.view.devicePixelRatio).ceil(),
      bytes: () => t.store.attachedPicture(file),
      thumbnails: t.store.thumbnails,
    ).resolve(ImageConfiguration.empty);
    var drawn = false;
    final listener = ImageStreamListener((info, _) {
      info.dispose();
      drawn = true;
    });
    stream.addListener(listener);
    addTearDown(() => stream.removeListener(listener));
    t.apply(const ChatsUpdate(chats: []));
    await settle(tester);
    expect(find.byType(MessagePictures, skipOffstage: false), findsNothing);
    pending.complete(png);
    await drawUntil(
      tester,
      () => drawn,
      what: "the other subscriber's thumbnail",
    );
    expect(t.downloaded, [file.hash]);
    expect(t.store.thumbnails.cache.currentSize, 0);
  });

  testWidgets("a pending send becoming a node and another chat's deletion "
      "leave this viewer open", (tester) async {
    final png = await drawnPng(tester, 60, 40);
    final files = [attachment("a.png")];
    final t = await pumpList(
      tester,
      store: serving({"a.png": png}),
      blocks: [
        Block(
          key: "send-1",
          content: PendingSendBlockContent(
            text: "Look",
            shown: const [],
            attachments: files,
            continues: false,
          ),
        ),
      ],
    );
    final a = chatSummary("a", "Here");
    t.apply(ChatsUpdate(chats: [a, chatSummary("b", "Elsewhere")]));
    await open(tester, "a.png");
    t.openChat([carrying(files, text: "Look")]);
    await settle(tester);
    expect(find.text("a.png"), findsOne);
    t.apply(ChatsUpdate(chats: [a]));
    await settle(tester);
    expect(find.text("a.png"), findsOne);
    await tester.tap(find.byTooltip("Close"));
    await settle(tester);
    expect(find.byType(PictureViewer), findsNothing);
    expect(thumbnail("a.png"), findsOne);
  });

  testWidgets("a detached gallery keeps its own pending thumbnail "
      "and returns focus to Messages", (tester) async {
    final png = await drawnPng(tester, 60, 40);
    final pending = Completer<Uint8List>();
    final t = TestStore()
      ..answerDownload = (hash) =>
          hash == "hash-b.png" ? pending.future : Future.value(png);
    final files = [
      attachment("a.png"),
      attachment("b.png"),
      attachment("c.png"),
    ];
    await pumpList(
      tester,
      store: t,
      blocks: [
        Block(
          key: "request",
          content: PendingSendBlockContent(
            text: "Look",
            shown: const [],
            attachments: files,
            continues: false,
          ),
        ),
      ],
    );
    await drawUntil(tester, () => t.downloaded.contains("hash-b.png"));
    focusOf(tester, "a.png").requestFocus();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    t.openChat([
      carrying([attachment("other.png")]),
    ]);
    await settle(tester);
    expect(find.text("1 of 3"), findsOne);
    pending.completeError(const FormatException("Gone"));
    await untilShown(tester, find.text("1 of 2"));
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await settle(tester);
    expect(find.text("c.png"), findsOne);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(FocusManager.instance.primaryFocus?.debugLabel, "Messages");
    expect(t.downloaded.where((hash) => hash == "hash-b.png"), hasLength(1));
  });

  testWidgets("disposed rows release queued and stalled thumbnails "
      "but a shared subscriber keeps its read", (tester) async {
    final png = await drawnPng(tester, 60, 40);
    final stalled = Completer<Uint8List>();
    final t = TestStore()
      ..answerDownload = (hash) =>
          hash == "hash-a.png" ? stalled.future : Future.value(png);
    await pumpList(
      tester,
      store: t,
      blocks: [
        Block(
          key: "request",
          content: PendingSendBlockContent(
            text: "",
            shown: const [],
            attachments: [
              attachment("a.png"),
              attachment("gone.png"),
              attachment("shared.png"),
            ],
            continues: false,
          ),
        ),
      ],
    );
    await tester.pump();
    expect(t.downloaded, ["hash-a.png"]);
    t.openChat([
      carrying([attachment("shared.png"), attachment("fresh.png")]),
    ]);
    await drawUntil(tester, () => t.store.thumbnails.cache.currentSize == 2);
    expect(t.downloaded, ["hash-a.png", "hash-shared.png", "hash-fresh.png"]);
    stalled.complete(png);
    await settle(tester);
    expect(t.store.thumbnails.pendingCount, 0);
    expect(t.store.thumbnails.cache.currentSize, 2);
  });

  testWidgets("scrolling past stalled downloads bounds actual reads", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    final active = <String, Completer<Uint8List>>{};
    final t = TestStore()
      ..answerDownload = (hash) {
        final read = Completer<Uint8List>();
        active[hash] = read;
        return read.future.whenComplete(() {
          active.remove(hash);
        });
      };
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    // Space the rows farther apart than the viewport and its cache.
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: ListView.builder(
            controller: scroll,
            itemExtent: 1600,
            itemCount: 12,
            itemBuilder: (_, i) => MessagePictures(
              files: [attachment("$i.png")],
              pictures: t.store.attached,
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(active.keys, ["hash-0.png"]);
    for (var i = 1; i < 12; i++) {
      scroll.jumpTo(1600.0 * i + 500);
      await tester.pump();
      await tester.pump();
      expect(thumbnail("$i.png"), findsOne);
      expect(active.keys, ["hash-0.png", "hash-1.png"]);
    }
    // A viewer shares the limit. Dismissing it drops its waiting original.
    for (var i = 0; i < 3; i++) {
      await open(tester, "11.png");
      expect(find.byType(PictureViewer), findsOne);
      expect(t.store.thumbnails.waitingCount, 1);
      await tester.tap(find.byTooltip("Close"));
      await tester.pump();
      expect(t.store.thumbnails.waitingCount, 0);
      await settle(tester);
      expect(active.keys, ["hash-0.png", "hash-1.png"]);
    }
    active["hash-1.png"]!.completeError(const FormatException("Gone"));
    await tester.pump();
    expect(active.keys, ["hash-0.png", "hash-11.png"]);
    expect(t.downloaded, ["hash-0.png", "hash-1.png", "hash-11.png"]);
    active["hash-11.png"]!.complete(png);
    await drawUntil(tester, () => t.store.thumbnails.cache.currentSize == 1);
    active["hash-0.png"]!.complete(png);
    await settle(tester);
    expect(active, isEmpty);
    expect(t.store.thumbnails.cache.currentSize, 1);
  });

  testWidgets("a picked file and an upload pass two stalled downloads", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    final stalled = Completer<Uint8List>();
    final t = TestStore()..answerDownload = (_) => stalled.future;
    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([attachment("a.png")]),
      ],
    );
    await open(tester, "a.png");
    await tester.tap(find.byTooltip("Close"));
    await settle(tester);
    expect(t.downloaded, ["hash-a.png", "hash-a.png"]);

    Future<void> attach(String draft, String name) => t.store.attach(
      draft,
      name: name,
      size: png.length,
      mediaType: "image/png",
      read: () async => png,
    );
    await attach("sent", "here.png");
    t.store.clearFiles("sent");
    final pending = Completer<AttachmentView>();
    t.answerAttach = (_, _, _) => pending.future;
    final upload = attach("a", "picked.png");
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: Column(
            children: [
              MessagePictures(
                files: [attachment("queued.png"), attachment("here.png")],
                pictures: t.store.attached,
              ),
              Composer(store: t.store, chat: "a", run: null),
            ],
          ),
        ),
      ),
    );
    Finder drawn(Finder inWidget) =>
        find.descendant(of: inWidget, matching: find.byType(RawImage));
    await untilShown(tester, drawn(thumbnail("here.png")));
    await untilShown(tester, drawn(find.byType(Composer)));
    await open(tester, "here.png");
    await untilShown(tester, drawn(find.byType(PictureViewer)));
    expect(t.store.thumbnails.waitingCount, 0);
    await tester.tap(find.byTooltip("Close"));
    await settle(tester);
    pending.complete(attachment("picked.png"));
    await upload;
    await tester.pump();
    await untilShown(tester, drawn(find.byType(Composer)));
    await tester.pumpWidget(const SizedBox.shrink());
    stalled.complete(png);
    await settle(tester);
    expect(t.downloaded, ["hash-a.png", "hash-a.png"]);
  });

  testWidgets("a failed original retries image and Share together on revisit", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    var reads = 0;
    final t = TestStore()
      ..answerDownload = (hash) async {
        if (hash == "hash-a.png" && ++reads == 2) {
          throw const FormatException("Offline");
        }
        return png;
      };
    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([attachment("a.png"), attachment("b.png")]),
      ],
    );
    await drawUntil(tester, () => t.store.thumbnails.cache.currentSize == 2);
    await open(tester, "a.png");
    await untilShown(tester, find.text("This picture can't be shown."));
    IconButton share() => tester.widget<IconButton>(
      find.widgetWithIcon(IconButton, LxIcons.share),
    );
    expect(share().onPressed, isNull);
    final stage = find.byType(InteractiveViewer);
    await tester.tap(stage);
    await tester.pump(const Duration(milliseconds: 80));
    await tester.tap(stage);
    await settle(tester);
    expect(
      tester
          .widget<InteractiveViewer>(stage)
          .transformationController!
          .value
          .getMaxScaleOnAxis(),
      greaterThan(1),
    );
    expect(reads, 2);
    expect(share().onPressed, isNull);
    expect(find.text("This picture can't be shown."), findsOne);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await settle(tester);
    await untilShown(
      tester,
      find.descendant(of: stage, matching: find.byType(RawImage)),
    );
    // Hold just past halfway so B is still on screen when A retries.
    final pages = find.byType(PageView);
    final width = tester.getSize(pages).width;
    final drag = await tester.startGesture(
      tester.getCenter(pages) - Offset(width * 0.35, 0),
    );
    await drag.moveBy(const Offset(24, 0));
    await tester.pump();
    await drag.moveBy(Offset(width * 0.53, 0));
    await tester.pump();
    await tester.pump();
    expect(
      tester.widget<PageView>(pages).controller!.page,
      inInclusiveRange(0.1, 0.49),
    );
    expect(find.text("1 of 2"), findsOne);
    final gallery = tester.widget<PictureViewer>(find.byType(PictureViewer));
    expect(
      gallery.bytes.keys,
      unorderedEquals([attachment("a.png"), attachment("b.png")]),
    );
    await drawUntil(
      tester,
      () =>
          find
              .descendant(of: stage, matching: find.byType(RawImage))
              .evaluate()
              .length ==
          2,
      what: "both originals during the retry",
    );
    expect(share().onPressed, isNotNull);
    expect(find.text("a.png"), findsOne);
    expect(reads, 3);
    expect(t.downloaded.where((hash) => hash == "hash-b.png"), hasLength(2));
    await drag.up();
    await settle(tester);
  });

  testWidgets("a render error still allows sharing the downloaded bytes", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    final data = garbled(png);
    final saver = TestSaver(keeps: false);
    var reads = 0;
    final t = TestStore(saver: saver)
      ..answerDownload = (_) async => ++reads == 1 ? png : data;
    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([attachment("a.png")]),
      ],
    );
    await drawUntil(tester, () => t.store.thumbnails.cache.currentSize == 1);
    await open(tester, "a.png");
    await untilShown(tester, find.text("This picture can't be shown."));
    await tester.tap(find.byTooltip("Share"));
    await drawUntil(tester, () => saver.handedOver.isNotEmpty);
    expect(File(saver.handedOver.single).readAsBytesSync(), data);
    expect(reads, 2);
  });

  testWidgets("a covered chat stays unseen across pane replacement "
      "until the gallery closes, and New chat dismisses it", (tester) async {
    final png = await drawnPng(tester, 60, 40);
    final viewing = <String?>[];
    final t = serving({"a.png": png})
      ..signIn()
      ..openChat([
        carrying([attachment("a.png")]),
      ])
      ..onDispatch = (intent) {
        if (intent is ViewingIntent) viewing.add(intent.chat);
      };
    final pane = ValueNotifier(0);
    addTearDown(pane.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: ValueListenableBuilder(
            valueListenable: pane,
            builder: (_, n, _) => ChatPane(key: ValueKey(n), store: t.store),
          ),
        ),
      ),
    );
    expect(viewing.last, "a");
    await open(tester, "a.png");
    await tester.pump();
    expect(viewing.last, isNull);
    final hidden = viewing.length;
    pane.value++;
    await settle(tester);
    expect(viewing.skip(hidden), isNot(contains("a")));
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    await tester.pump();
    expect(viewing.last, "a");
    await open(tester, "a.png");
    t.apply(const ChatUpdate(chat: null));
    await settle(tester);
    expect(find.byType(PictureViewer), findsNothing);
    expect(viewing.last, isNull);
  });

  for (final viewing in [false, true]) {
    testWidgets("a new density retries a chip and restores it "
        "${viewing ? "without changing selection" : "when opened"}", (
      tester,
    ) async {
      final png = await drawnPng(tester, 60, 40);
      final retry = Completer<Uint8List>();
      var reads = 0;
      final t = TestStore()
        ..answerDownload = (hash) async {
          if (hash == "hash-a.png") {
            if (++reads == 1) throw const FormatException("Offline");
            return retry.future;
          }
          return png;
        };
      await pumpList(
        tester,
        store: t,
        blocks: [
          carrying([attachment("a.png"), attachment("b.png")]),
        ],
      );
      await untilShown(tester, find.widgetWithText(FileChip, "a.png"));
      if (viewing) {
        focusOf(tester, "b.png").requestFocus();
        await tester.pump();
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await settle(tester);
        expect(find.text("b.png"), findsOne);
      }

      final messages = find.byType(MessagePictures, skipOffstage: false);
      final row = tester.element(messages);
      tester.view.devicePixelRatio = tester.view.devicePixelRatio == 2 ? 3 : 2;
      addTearDown(tester.view.resetDevicePixelRatio);
      // The row can ask twice within one frame.
      await drawUntil(tester, () => reads >= 2, what: "the retry");
      await tester.pump();
      expect(find.text("2 of 2"), findsNothing);
      TransformationController? zoom;
      FocusNode? share;
      if (viewing) {
        final stage = find.byType(InteractiveViewer);
        await tester.tap(stage);
        await tester.pump(const Duration(milliseconds: 80));
        await tester.tap(stage);
        await settle(tester);
        zoom = tester
            .widget<InteractiveViewer>(stage)
            .transformationController!;
        expect(zoom.value.getMaxScaleOnAxis(), greaterThan(1));
        share = Focus.of(
          tester.element(find.byIcon(LxIcons.share)),
          createDependency: false,
        );
        share.requestFocus();
        await tester.pump();
        expect(share.hasFocus, isTrue);
      }
      retry.complete(png);
      await drawUntil(
        tester,
        () =>
            find
                .descendant(
                  of: messages,
                  matching: find.byType(RawImage, skipOffstage: false),
                  skipOffstage: false,
                )
                .evaluate()
                .length ==
            2,
        what: "the recovered thumbnail",
      );
      expect(tester.element(messages), same(row));
      if (viewing) {
        await untilShown(tester, find.text("2 of 2"));
        expect(find.text("b.png"), findsOne);
        expect(share!.hasFocus, isTrue);
        expect(
          tester
              .widget<InteractiveViewer>(find.byType(InteractiveViewer))
              .transformationController,
          same(zoom),
        );
        expect(zoom!.value.getMaxScaleOnAxis(), greaterThan(1));
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
        await settle(tester);
      } else {
        await open(tester, "a.png");
      }
      expect(find.text("1 of 2"), findsOne);
      expect(find.text("a.png"), findsOne);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await settle(tester);
      if (viewing) expect(focusOf(tester, "a.png").hasFocus, isTrue);
    });
  }

  for (final first in [true, false]) {
    testWidgets("a late failure ${first ? "after" : "before"} the open picture "
        "keeps its selection and skips the chip", (tester) async {
      final png = await drawnPng(tester, 60, 40);
      final pending = Completer<Uint8List>();
      final t = TestStore()
        ..answerDownload = (hash) =>
            hash == "hash-b.png" ? pending.future : Future.value(png);
      await pumpList(
        tester,
        store: t,
        blocks: [
          carrying([
            attachment("a.png"),
            attachment("b.png"),
            attachment("c.png"),
          ]),
        ],
      );
      final start = first ? "a.png" : "c.png";
      final end = first ? "c.png" : "a.png";
      focusOf(tester, start).requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await settle(tester);
      expect(find.text(first ? "1 of 3" : "3 of 3"), findsOne);
      await drawUntil(
        tester,
        () => t.downloaded.contains("hash-b.png"),
        what: "the second thumbnail",
      );
      pending.completeError(const FormatException("Gone"));
      await untilShown(tester, find.text(first ? "1 of 2" : "2 of 2"));
      expect(find.text(start), findsOne);
      await tester.sendKeyEvent(
        first ? LogicalKeyboardKey.arrowRight : LogicalKeyboardKey.arrowLeft,
      );
      await settle(tester);
      expect(find.text(end), findsOne);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await settle(tester);
      expect(focusOf(tester, end).hasFocus, isTrue);
    });
  }

  testWidgets("a picture shows as its thumbnail, any other file as its chip", (
    tester,
  ) async {
    final wide = await drawnPng(tester, 600, 300);
    final t = serving({"wide.png": wide});
    await pumpList(
      tester,
      store: t,
      blocks: [
        carrying([
          attachment("wide.png"),
          attachment("notes.txt", mediaType: "text/plain"),
          attachment("IMG_1.heic", mediaType: "image/heic"),
        ], text: "Look"),
      ],
    );

    // A plain square while it loads, then in its own shape.
    expect(tester.getSize(thumbnail("wide.png")), const Size.square(240));
    await drawUntil(
      tester,
      () => tester.getSize(thumbnail("wide.png")) == const Size(240, 120),
      what: "the picture",
    );
    expect(find.widgetWithText(FileChip, "wide.png"), findsNothing);
    expect(find.widgetWithText(FileChip, "notes.txt"), findsOne);
    expect(find.widgetWithText(FileChip, "IMG_1.heic"), findsOne);
    expect(thumbnail("IMG_1.heic"), findsNothing);
    expect(find.text("Look"), findsOne);
    expect(t.downloaded, ["hash-wide.png"]);
  });

  testWidgets("several pictures are square tiles, three to a row", (
    tester,
  ) async {
    final png = await drawnPng(tester, 600, 300);
    const names = ["a.png", "b.png", "c.png", "d.png"];
    await pumpList(
      tester,
      store: serving({for (final name in names) name: png}),
      blocks: [
        carrying([for (final name in names) attachment(name)]),
      ],
    );
    // Each draws its picture once it has it.
    await drawUntil(
      tester,
      () => find.byType(RawImage).evaluate().length == names.length,
      what: "the pictures",
    );
    for (final name in names) {
      expect(tester.getSize(thumbnail(name)), const Size.square(120));
    }
    final top = tester.getTopLeft(thumbnail("a.png")).dy;
    expect(tester.getTopLeft(thumbnail("c.png")).dy, top);
    expect(tester.getTopLeft(thumbnail("d.png")).dy, greaterThan(top));
  });

  testWidgets("a picture whose bytes can't be had, pass the check or be "
      "drawn, is its chip", (tester) async {
    final png = await drawnPng(tester, 60, 40);
    await pumpList(
      tester,
      store: serving({
        // A decoder would draw it, but the check refuses it as a JPEG.
        "labelled.jpg": png,
        // Its header passes the check, but no decoder draws the rest.
        "garbled.png": garbled(png),
      }),
      blocks: [
        carrying([
          attachment("gone.png"),
          attachment("labelled.jpg", mediaType: "image/jpeg"),
          attachment("garbled.png"),
        ]),
      ],
    );
    await drawUntil(
      tester,
      () => find.byType(FileChip).evaluate().length == 3,
      what: "the chips",
    );
    for (final name in ["gone.png", "labelled.jpg", "garbled.png"]) {
      expect(thumbnail(name), findsNothing);
    }
  });

  testWidgets("a pending message draws its pictures too", (tester) async {
    final png = await drawnPng(tester, 300, 600);
    await pumpList(
      tester,
      store: serving({"tall.png": png}),
      blocks: [
        Block(
          key: "2",
          content: PendingSendBlockContent(
            text: "And this",
            shown: const [],
            attachments: [attachment("tall.png")],
            continues: false,
          ),
        ),
      ],
    );
    await drawUntil(
      tester,
      () => tester.getSize(thumbnail("tall.png")) == const Size(120, 240),
      what: "the picture",
    );
  });

  testWidgets("a photo stored turned shows upright, small and in the viewer", (
    tester,
  ) async {
    // The fake's mug is stored 320 by 240, with the EXIF orientation 6,
    // which turns it a quarter clockwise.
    final mug = File("../client/src/fake/turned-mug.jpg").readAsBytesSync();
    await pumpList(
      tester,
      store: serving({"mug.jpg": mug}),
      blocks: [
        carrying([attachment("mug.jpg", mediaType: "image/jpeg")]),
      ],
    );
    await drawUntil(
      tester,
      () => tester.getSize(thumbnail("mug.jpg")) == const Size(180, 240),
      what: "the mug upright",
    );

    await open(tester, "mug.jpg");
    final shown = find.descendant(
      of: find.byType(PictureViewer),
      matching: find.byType(RawImage),
    );
    // The viewer draws a spinner until the picture's first frame.
    await untilShown(tester, shown);
    final image = tester.widget<RawImage>(shown).image!;
    expect((image.width, image.height), (240, 320));
  });

  testWidgets("the viewer moves among the message's pictures, and closes", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    const names = ["a.png", "b.png", "c.png"];
    await pumpList(
      tester,
      store: serving({for (final name in names) name: png}),
      blocks: [
        carrying([for (final name in names) attachment(name)]),
      ],
    );

    await open(tester, "b.png");
    expect(find.byType(PictureViewer), findsOne);
    expect(find.text("b.png"), findsOne);
    expect(find.text("2 of 3"), findsOne);

    // An arrow key goes on, but not past the last.
    for (final _ in [1, 2]) {
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await settle(tester);
    }
    expect(find.text("c.png"), findsOne);
    expect(find.text("3 of 3"), findsOne);

    // A swipe goes back.
    await tester.fling(find.byType(PageView), const Offset(400, 0), 1000);
    await settle(tester);
    expect(find.text("2 of 3"), findsOne);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
    await settle(tester);
    expect(find.text("1 of 3"), findsOne);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(find.byType(PictureViewer), findsNothing);

    // Its Close closes it too.
    await open(tester, "a.png");
    await tester.tap(find.byTooltip("Close"));
    await settle(tester);
    expect(find.byType(PictureViewer), findsNothing);
  });

  testWidgets("double tap zooms a picture, a drag pans, then zooms back", (
    tester,
  ) async {
    final png = await drawnPng(tester, 600, 400);
    await pumpList(
      tester,
      store: serving({"a.png": png, "b.png": png}),
      blocks: [
        carrying([attachment("a.png"), attachment("b.png")]),
      ],
    );
    await open(tester, "a.png");
    final stage = find.byType(InteractiveViewer);
    await untilShown(
      tester,
      find.descendant(of: stage, matching: find.byType(RawImage)),
    );
    final zoom = tester
        .widget<InteractiveViewer>(stage)
        .transformationController!;
    Future<void> twice() async {
      await tester.tap(stage);
      await tester.pump(const Duration(milliseconds: 80));
      await tester.tap(stage);
      await settle(tester);
    }

    await twice();
    expect(zoom.value.getMaxScaleOnAxis(), greaterThan(1));
    final before = zoom.value.getTranslation().x;
    await tester.drag(stage, const Offset(-160, 0));
    await settle(tester);
    expect(find.text("1 of 2"), findsOne);
    expect(zoom.value.getTranslation().x, lessThan(before));
    await twice();
    expect(zoom.value.getMaxScaleOnAxis(), 1);
  });

  testWidgets("the viewer counts and moves among only the pictures drawn", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    await pumpList(
      tester,
      store: serving({"a.png": png, "labelled.jpg": png, "c.png": png}),
      blocks: [
        carrying([
          attachment("a.png"),
          attachment("labelled.jpg", mediaType: "image/jpeg"),
          attachment("c.png"),
        ]),
      ],
    );
    await drawUntil(
      tester,
      () => find.byType(FileChip).evaluate().length == 1,
      what: "the chip",
    );
    await open(tester, "a.png");
    expect(find.text("1 of 2"), findsOne);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await settle(tester);
    expect(find.text("c.png"), findsOne);
    expect(find.text("2 of 2"), findsOne);
  });

  testWidgets("the viewer names a picture that has no name for its type", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    const unnamed = AttachmentView(
      hash: "hash-unnamed",
      mediaType: "image/png",
      size: 2048,
    );
    await pumpList(
      tester,
      store: serving({"unnamed": png}),
      blocks: [
        carrying([unnamed]),
      ],
    );
    await open(tester, "image/png");
    expect(find.text("picture.png"), findsOne);
  });

  testWidgets("a picture opened by a key has the focus back, at the last one", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    await pumpList(
      tester,
      store: serving({"a.png": png, "b.png": png}),
      blocks: [
        carrying([attachment("a.png"), attachment("b.png")]),
      ],
    );
    focusOf(tester, "a.png").requestFocus();
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(find.text("1 of 2"), findsOne);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);

    expect(find.byType(PictureViewer), findsNothing);
    expect(focusOf(tester, "b.png").hasFocus, isTrue);
  });

  testWidgets(
    "on a desktop, the viewer's side buttons move",
    (tester) async {
      final png = await drawnPng(tester, 60, 40);
      await pumpList(
        tester,
        store: serving({"a.png": png, "b.png": png}),
        blocks: [
          carrying([attachment("a.png"), attachment("b.png")]),
        ],
      );
      await open(tester, "a.png");
      IconButton side(String tooltip) => tester.widget<IconButton>(
        find.ancestor(
          of: find.byTooltip(tooltip),
          matching: find.byType(IconButton),
        ),
      );
      expect(side("Previous picture").onPressed, isNull);

      await tester.tap(find.byTooltip("Next picture"));
      await settle(tester);
      expect(find.text("2 of 2"), findsOne);
      expect(side("Next picture").onPressed, isNull);
      expect(find.byTooltip("Save"), findsOne);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets("a phone's viewer shares, and has no side buttons", (
    tester,
  ) async {
    final png = await drawnPng(tester, 60, 40);
    await pumpList(
      tester,
      store: serving({"a.png": png, "b.png": png}),
      blocks: [
        carrying([attachment("a.png"), attachment("b.png")]),
      ],
    );
    await open(tester, "a.png");
    expect(find.byTooltip("Share"), findsOne);
    expect(find.byTooltip("Next picture"), findsNothing);
  });

  testWidgets("a narrow screen with large text keeps controls reachable "
      "and paging retains at most two originals", (tester) async {
    tester.view.physicalSize =
        const Size(320, 800) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(accessibleNavigation: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final png = await drawnPng(tester, 60, 40);
    const names = [
      "a.png",
      "b.png",
      "c.png",
      "A very long filename with several spaces and many words.png",
    ];
    await pumpList(
      tester,
      store: serving({for (final n in names) n: png}),
      blocks: [
        carrying([for (final n in names) attachment(n)]),
      ],
    );
    await open(tester, "a.png");
    for (final name in names.skip(1)) {
      await tester.tap(find.byTooltip("Next picture"));
      await settle(tester);
      expect(find.text(name), findsOne);
      final viewer = tester.widget<PictureViewer>(find.byType(PictureViewer));
      expect(viewer.bytes.length, lessThanOrEqualTo(2));
      expect(viewer.bytes.keys, contains(attachment(name)));
    }
    expect(tester.widget<Text>(find.text(names.last)).maxLines, 1);
    expect(find.byTooltip("Share").hitTestable(), findsOne);
    await tester.tap(find.byTooltip("Close"));
    await settle(tester);
    expect(find.byType(PictureViewer), findsNothing);
  });

  testWidgets("to a screen reader, a thumbnail is a button, the viewer a "
      "dialog named for its picture", (tester) async {
    final semantics = tester.ensureSemantics();
    final png = await drawnPng(tester, 60, 40);
    await pumpList(
      tester,
      store: serving({"a.png": png}),
      blocks: [
        carrying([attachment("a.png")]),
      ],
    );
    expect(
      tester.getSemantics(thumbnail("a.png")),
      isSemantics(label: "Picture a.png", isButton: true, hasTapAction: true),
    );

    await open(tester, "a.png");
    expect(
      tester.getSemantics(
        find.byWidgetPredicate(
          (widget) =>
              widget is Semantics && (widget.properties.namesRoute ?? false),
        ),
      ),
      isSemantics(label: "a.png", namesRoute: true, scopesRoute: true),
    );
    semantics.dispose();
  });
}
