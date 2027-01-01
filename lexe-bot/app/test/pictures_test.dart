// The pictures' card: each picture downloaded once while kept, through
// the core's check, and drawn from its bytes in a box of one size, its
// caption alone if it can't be, and its link opened as a reply's is.

import 'dart:async' show Completer;
import 'dart:convert' show base64;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AttachmentView,
        PictureView,
        PicturesBlockContent,
        ReadySessionView,
        SendIntent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/pictures.dart' show LoadPicture, PicturesCard;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fake.dart' show drawUntil, startFake, until;
import 'fixtures.dart';

/// A PNG of 4 by 4 pixels.
final Uint8List png = base64.decode(
  "iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAIAAAAmkwkpAAAAEElEQVR42mM4UaEBRwzEcQB"
  "TUhaB8auhQAAAAABJRU5ErkJggg==",
);

/// A picture whose file, a PNG of `png`'s size, has hash `hash`.
PictureView picture(String hash, {String? caption, String? link}) =>
    PictureView(
      file: AttachmentView(
        hash: hash,
        name: "$hash.png",
        mediaType: "image/png",
        size: png.length,
      ),
      caption: caption,
      link: link,
    );

/// The card of `pictures`, whose bytes `load` gives.
Future<void> pumpCard(
  WidgetTester tester,
  LoadPicture load,
  List<PictureView> pictures,
) => tester.pumpWidget(
  MaterialApp(
    theme: LxTheme.light(),
    home: Scaffold(
      body: PicturesCard(
        pictures: PicturesBlockContent(call: "n-call", pictures: pictures),
        load: load,
      ),
    ),
  ),
);

/// The pictures' boxes, each of one size.
final Finder boxes = find.byWidgetPredicate(
  (widget) =>
      widget is Container &&
      widget.constraints ==
          const BoxConstraints.tightFor(width: 160, height: 160),
);

void main() {
  testWidgets("a picture's box is quiet until its bytes come", (tester) async {
    final t = TestStore();
    final downloads = <String, Completer<Uint8List>>{};
    t.answerDownload = (hash) => (downloads[hash] = Completer()).future;
    await pumpCard(tester, t.store.picture, [
      picture("a", caption: "Blue mug"),
      picture("b"),
    ]);
    expect(t.downloaded, ["a", "b"]);
    expect(boxes, findsNWidgets(2));
    expect(find.byType(Image), findsNothing);
    // Each box says its caption, else its place, and the caption under it
    // isn't read twice.
    expect(find.bySemanticsLabel("Blue mug"), findsOneWidget);
    expect(find.bySemanticsLabel("Picture 2"), findsOneWidget);
    expect(find.text("Blue mug"), findsOneWidget);

    downloads["a"]!.complete(png);
    downloads["b"]!.complete(png);
    await tester.pump();
    final images = tester.widgetList<Image>(find.byType(Image)).toList();
    expect(
      [for (final image in images) image.semanticLabel],
      ["Blue mug", "Picture 2"],
    );
    // Drawn from the bytes downloaded, decoded at most to the box's size.
    final image = images.first.image as ResizeImage;
    expect((image.imageProvider as MemoryImage).bytes, same(png));
    final px = (160 * tester.view.devicePixelRatio).ceil();
    expect((image.width, image.height), (px, px));
    expect(image.policy, ResizeImagePolicy.fit);
    expect(boxes, findsNWidgets(2));
    expect(find.bySemanticsLabel("Blue mug"), findsOneWidget);
  });

  testWidgets("a picture is downloaded once while it is kept", (tester) async {
    final t = TestStore()..answerDownload = (_) async => png;
    await pumpCard(tester, t.store.picture, [picture("a"), picture("a")]);
    await tester.pump();
    await pumpCard(tester, t.store.picture, const []);
    await pumpCard(tester, t.store.picture, [picture("a")]);
    await tester.pump();
    expect(t.downloaded, ["a"]);
    expect(find.byType(Image), findsOneWidget);
  });

  test("the store keeps the last 32 pictures", () async {
    final t = TestStore()..answerDownload = (_) async => png;
    for (var i = 0; i <= 32; i++) {
      await t.store.picture(picture("$i").file);
    }
    await t.store.picture(picture("32").file);
    await t.store.picture(picture("1").file);
    await t.store.picture(picture("0").file);
    expect(t.downloaded, [for (var i = 0; i <= 32; i++) "$i", "0"]);
  });

  testWidgets("a picture that can't come shows its caption alone", (
    tester,
  ) async {
    final t = TestStore()
      ..answerDownload = (_) async => throw const FormatException("Gone");
    await pumpCard(tester, t.store.picture, [
      picture("a", caption: "Blue mug"),
      picture("b"),
    ]);
    await tester.pump();
    expect(boxes, findsNothing);
    expect(find.byType(Image), findsNothing);
    expect(find.bySemanticsLabel("Blue mug"), findsOneWidget);
    expect(find.bySemanticsLabel("Picture 2"), findsNothing);

    // Shown again, it's downloaded again.
    t.answerDownload = (_) async => png;
    await pumpCard(tester, t.store.picture, const []);
    await pumpCard(tester, t.store.picture, [
      picture("a", caption: "Blue mug"),
    ]);
    await tester.pump();
    expect(t.downloaded, ["a", "b", "a"]);
    expect(find.byType(Image), findsOneWidget);
  });

  testWidgets("on the fake, a picture the core refuses shows its caption", (
    tester,
  ) async {
    // The fake's third mug, asked for "broken", is a PNG whose header
    // claims 30,000 by 30,000 pixels. It starts outside the test's fake
    // clock, which would hold its replies.
    final started = await tester.runAsync(() async {
      final store = startFake("signed_in");
      PicturesBlockContent? shown() => [
        for (final key in store.blocks.keys)
          if (store.blocks[key].value.content
              case final PicturesBlockContent pictures)
            pictures,
      ].firstOrNull;
      await until(() => store.session.value is ReadySessionView);
      store.dispatch(const SendIntent(text: "Show me a broken picture"));
      await until(() => shown() != null);
      return (store, shown()!.pictures);
    });
    final (store, pictures) = started!;
    await pumpCard(tester, store.picture, pictures);
    expect(boxes, findsNWidgets(3));
    final goodCaptions = {pictures[0].caption!, pictures[1].caption!};
    final goodImages = find.byWidgetPredicate(
      (widget) =>
          widget is Image && goodCaptions.contains(widget.semanticLabel),
    );
    await drawUntil(
      tester,
      () => boxes.evaluate().length == 2 && goodImages.evaluate().length == 2,
      what: "both good pictures to load and the refused box to disappear",
    );
    expect(find.bySemanticsLabel(pictures[2].caption!), findsOneWidget);
  });

  testWidgets("a picture's link opens as a reply's does", (tester) async {
    final launcher = RecordingLauncher();
    final was = UrlLauncherPlatform.instance;
    UrlLauncherPlatform.instance = launcher;
    addTearDown(() => UrlLauncherPlatform.instance = was);
    final t = TestStore()..answerDownload = (_) async => png;
    await pumpCard(tester, t.store.picture, [
      picture("a", caption: "Blue", link: "https://shop.example/mugs/blue"),
      picture("b", caption: "Green"),
      picture("c", caption: "Red", link: "https://bank.example@evil.example"),
      picture("d", caption: "Grey", link: "javascript:alert(1)"),
    ]);
    await tester.pump();
    for (final caption in ["Blue", "Green", "Red", "Grey"]) {
      await tester.tap(find.text(caption));
    }
    await tester.pump();
    expect(launcher.opened, ["https://shop.example/mugs/blue"]);
    expect(find.byType(InkWell), findsOneWidget);
  });
}
