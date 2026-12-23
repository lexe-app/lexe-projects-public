// The cards of products, of places and of an order: each product's or
// place's picture downloaded through the core's check and drawn from its
// bytes in a box of one size, quiet while it comes or where there is none;
// each product card one link named by its product; a place's values, its
// page and its map by the person's system; and an order's steps, marked and
// in words.

import 'dart:async' show Completer;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AttachmentView,
        OrderBlockContent,
        OrderStage,
        OrderView,
        PlaceCardView,
        PlacesBlockContent,
        ProductView,
        ProductsBlockContent,
        RatingView,
        ReadySessionView,
        SendIntent;
import 'package:flutter/foundation.dart'
    show TargetPlatform, debugDefaultTargetPlatformOverride;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/cards.dart'
    show OrderCard, PlaceCards, ProductsCard;
import 'package:lexe_bot/widget/pictures.dart' show LoadPicture;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fake.dart' show drawUntil, startFake, until;
import 'fixtures.dart';
import 'pictures_test.dart' show png;

/// A product named `name`, with a picture of hash `hash` if one is given.
ProductView product(
  String name, {
  String? hash,
  String? price,
  String? shop,
  String? note,
  String? link,
}) => ProductView(
  name: name,
  link: link ?? "https://shop.example/${name.toLowerCase()}",
  price: price,
  shop: shop,
  note: note,
  picture: hash == null ? null : picture(hash),
);

Widget app(Widget card, {double width = 800}) => MaterialApp(
  theme: LxTheme.light(),
  home: Scaffold(
    body: Center(
      child: SizedBox(width: width, child: card),
    ),
  ),
);

/// The card of `products`, whose pictures `load` gives, `width` wide.
Future<void> pumpProducts(
  WidgetTester tester,
  LoadPicture load,
  List<ProductView> products, {
  double width = 800,
}) => tester.pumpWidget(
  app(
    ProductsCard(
      products: ProductsBlockContent(call: "n-call", products: products),
      load: load,
    ),
    width: width,
  ),
);

/// A picture of hash `hash`.
AttachmentView picture(String hash) => AttachmentView(
  hash: hash,
  name: "$hash.png",
  mediaType: "image/png",
  size: png.length,
);

/// A place with every value a page could give, with a picture of hash
/// `hash` if one is given.
PlaceCardView harbor({String? hash}) => PlaceCardView(
  name: "Harbor Park Courts",
  kind: "Tennis courts",
  address: "12 Quay Street, Bayview",
  rating: RatingView(score: "4.6", by: "Rate It", count: 1204),
  hours: "Lights until 10 PM",
  note: "Six lit courts, free to play",
  link: "https://www.rate.example/harbor-park",
  picture: hash == null ? null : picture(hash),
);

/// The card of `places`, whose pictures `load` gives, `width` wide.
Future<void> pumpPlaces(
  WidgetTester tester,
  LoadPicture load,
  List<PlaceCardView> places, {
  double width = 800,
}) => tester.pumpWidget(
  app(
    SingleChildScrollView(
      child: PlaceCards(
        places: PlacesBlockContent(call: "n-call", places: places),
        load: load,
      ),
    ),
    width: width,
  ),
);

/// An order at `stage`, with `more` of what the shop said.
OrderView order(
  OrderStage stage, {
  String? link,
  List<String> items = const [],
  String? tracking,
}) => OrderView(
  shop: "Mug Shop",
  stage: stage,
  items: items,
  number: "MS-1",
  total: "\$30.00",
  placed: "Dec 3",
  carrier: "UPS",
  tracking: tracking,
  arrives: "Today",
  link: link,
);

Future<void> pumpOrder(WidgetTester tester, OrderView order) =>
    tester.pumpWidget(
      app(
        OrderCard(
          order: OrderBlockContent(call: "n-call", order: order),
        ),
      ),
    );

/// The products' picture boxes, of the card's width a side.
Finder boxes(double side) => find.byWidgetPredicate(
  (widget) =>
      widget is Container &&
      widget.constraints == BoxConstraints.tightFor(width: side, height: side),
);

void main() {
  testWidgets("a product's box is quiet until its picture comes", (
    tester,
  ) async {
    final t = TestStore();
    final downloads = <String, Completer<Uint8List>>{};
    t.answerDownload = (hash) => (downloads[hash] = Completer()).future;
    await pumpProducts(tester, t.store.picture, [
      product("Blue", hash: "a", price: "\$18.00", shop: "Mug Shop"),
      product("Red", price: "\$12.00", note: "The cheapest"),
      product("Green", hash: "c"),
    ]);
    // Only products with pictures download one; each box is there.
    expect(t.downloaded, ["a", "c"]);
    expect(boxes(176), findsNWidgets(3));
    expect(find.byType(Image), findsNothing);
    for (final words in ["Blue", "\$18.00", "Mug Shop", "The cheapest"]) {
      expect(find.text(words), findsOneWidget);
    }

    downloads["a"]!.complete(png);
    downloads["c"]!.completeError(Exception("Not a picture"));
    await tester.pump();
    // One draws, decoded at most to its box; one that can't keeps its box.
    final images = tester.widgetList<Image>(find.byType(Image)).toList();
    expect(images.length, 1);
    final image = images.first.image as ResizeImage;
    expect((image.imageProvider as MemoryImage).bytes, same(png));
    final px = (176 * tester.view.devicePixelRatio).ceil();
    expect((image.width, image.height), (px, px));
    expect(boxes(176), findsNWidgets(3));
  });

  testWidgets("each card is one link, named by name, price and shop", (
    tester,
  ) async {
    final launcher = RecordingLauncher();
    final was = UrlLauncherPlatform.instance;
    UrlLauncherPlatform.instance = launcher;
    addTearDown(() => UrlLauncherPlatform.instance = was);
    final t = TestStore()..answerDownload = (_) async => png;
    final semantics = tester.ensureSemantics();
    await pumpProducts(tester, t.store.picture, [
      product("Blue", hash: "a", price: "\$18.00", shop: "Mug Shop"),
      product("Red", link: "https://bank.example@evil.example"),
      product("Grey", link: "javascript:alert(1)"),
    ]);
    await tester.pump();
    expect(
      tester.getSemantics(find.bySemanticsLabel("Blue, \$18.00, Mug Shop")),
      matchesSemantics(
        label: "Blue, \$18.00, Mug Shop",
        isLink: true,
        hasTapAction: true,
      ),
    );
    for (final name in ["Blue", "Red", "Grey"]) {
      await tester.tap(find.text(name));
    }
    await tester.pump();
    // Only a link the markdown rule takes opens.
    expect(launcher.opened, ["https://shop.example/blue"]);
    expect(find.byType(InkWell), findsOneWidget);
    semantics.dispose();
  });

  testWidgets("two products to a row on a phone, and at most 6", (
    tester,
  ) async {
    final t = TestStore()..answerDownload = (_) async => png;
    await pumpProducts(tester, t.store.picture, [
      for (var n = 0; n < 8; n++) product("$n"),
    ], width: 300);
    final side = (300 - 12) / 2;
    expect(boxes(side), findsNWidgets(6));
  });

  testWidgets("on the fake, products show with their pictures", (tester) async {
    // The fake starts outside the test's fake clock, which would hold its
    // replies.
    final started = await tester.runAsync(() async {
      final store = startFake("signed_in");
      ProductsBlockContent? shown() => [
        for (final key in store.blocks.keys)
          if (store.blocks[key].value.content
              case final ProductsBlockContent products)
            products,
      ].firstOrNull;
      await until(() => store.session.value is ReadySessionView);
      store.dispatch(const SendIntent(text: "Show me some products"));
      await until(() => shown() != null);
      return (store, shown()!.products);
    });
    final (store, products) = started!;
    await pumpProducts(tester, store.picture, products);
    expect(boxes(176), findsNWidgets(4));
    // The third has no picture; the others draw from the fake's blobs.
    await drawUntil(tester, () => find.byType(Image).evaluate().length == 3);
    expect(find.text(products[2].name), findsOneWidget);
  });

  testWidgets("a place shows each value a page gave; a bare one its name", (
    tester,
  ) async {
    final t = TestStore()..answerDownload = (_) async => png;
    final semantics = tester.ensureSemantics();
    await pumpPlaces(tester, t.store.picture, [
      harbor(hash: "a"),
      const PlaceCardView(name: "Cedar School Courts"),
    ]);
    await tester.pump();
    // Only a place with a picture downloads one; each box is there.
    expect(t.downloaded, ["a"]);
    expect(boxes(176), findsNWidgets(2));
    expect(find.byType(Image), findsOneWidget);
    for (final words in [
      "Harbor Park Courts",
      "Tennis courts",
      "★ 4.6 (1,204) · Rate It",
      "Lights until 10 PM",
      "12 Quay Street, Bayview",
      "Six lit courts, free to play",
      "rate.example",
      "Map",
      "Cedar School Courts",
    ]) {
      expect(find.text(words), findsOneWidget);
    }
    // The bare one has no links; the links are named by their place.
    expect(find.byType(InkWell), findsNWidgets(2));
    expect(
      tester.getSemantics(find.bySemanticsLabel("Harbor Park Courts on a map")),
      matchesSemantics(
        label: "Harbor Park Courts on a map",
        isLink: true,
        hasTapAction: true,
      ),
    );
    expect(
      find.bySemanticsLabel("Harbor Park Courts on rate.example"),
      findsOneWidget,
    );
    // The card reads as one node, its rating without the star.
    final rating = r"^Harbor Park Courts\n.*\n4\.6 \(1,204\) · Rate It\n";
    expect(find.bySemanticsLabel(RegExp(rating, dotAll: true)), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp("★")), findsNothing);
    semantics.dispose();
  });

  for (final (place, label, link) in [
    (
      const PlaceCardView(
        name: "Cedar",
        address: "12 Quay Street",
        link: "javascript:alert(1)",
      ),
      "Cedar\n12 Quay Street",
      "Cedar on a map",
    ),
    (
      const PlaceCardView(name: "Cedar", link: "https://rate.example"),
      "Cedar",
      "Cedar on rate.example",
    ),
  ]) {
    testWidgets("only the link is tappable for $link", (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpPlaces(tester, TestStore().store.picture, [place]);
      expect(find.byType(InkWell), findsOneWidget);
      expect(
        tester.getSemantics(find.bySemanticsLabel(label)),
        isSemantics(label: label, isLink: false, hasTapAction: false),
      );
      expect(
        tester.getSemantics(find.bySemanticsLabel(link)),
        matchesSemantics(label: link, isLink: true, hasTapAction: true),
      );
      expect(
        tester.getSize(find.byType(InkWell)).height,
        greaterThanOrEqualTo(32),
      );
      semantics.dispose();
    });
  }

  testWidgets("a rating can omit the count", (tester) async {
    await pumpPlaces(tester, TestStore().store.picture, [
      const PlaceCardView(
        name: "Cedar",
        rating: RatingView(score: "4.0", by: "Rate It"),
      ),
    ]);
    expect(find.text("★ 4.0 · Rate It"), findsOneWidget);
  });

  testWidgets("a long unbroken name takes at most two lines", (tester) async {
    final name = "Cedar" * 20;
    await pumpPlaces(tester, TestStore().store.picture, [
      PlaceCardView(name: name),
      const PlaceCardView(name: "Bay"),
    ], width: 300);
    final long = find.text(name);
    expect(tester.widget<Text>(long).overflow, TextOverflow.ellipsis);
    expect(
      tester.getSize(long).height,
      2 * tester.getSize(find.text("Bay")).height,
    );
  });

  testWidgets("a row's cards and links line up", (tester) async {
    await pumpPlaces(tester, TestStore().store.picture, [
      harbor(),
      const PlaceCardView(
        name: "Cedar",
        address: "1 Bay",
        link: "https://www.rate.example/cedar",
      ),
    ], width: 300);
    final cards = find.byWidgetPredicate(
      (w) =>
          w is Container &&
          w.constraints == const BoxConstraints.tightFor(width: 144),
    );
    expect(cards, findsNWidgets(2));
    final first = tester.getRect(cards.first);
    final last = tester.getRect(cards.last);
    expect(last.top, first.top);
    expect(last.height, first.height);
    for (final text in ["rate.example", "Map"]) {
      final links = find.text(text);
      expect(
        tester.getTopLeft(links.first).dy,
        tester.getTopLeft(links.last).dy,
      );
    }
  });

  testWidgets("a place opens its page and encodes one query on every map", (
    tester,
  ) async {
    final was = UrlLauncherPlatform.instance;
    addTearDown(() => UrlLauncherPlatform.instance = was);
    const place = PlaceCardView(
      name: "Café & Bay (#1?) 50%",
      address: "2 Quay & Río (#3?) 4%",
      link: "https://www.rate.example/harbor-park",
    );
    const query =
        "Caf%C3%A9%20%26%20Bay%20(%231%3F)%2050%25%2C%20"
        "2%20Quay%20%26%20R%C3%ADo%20(%233%3F)%204%25";
    const web = "https://www.google.com/maps/search/?api=1&query=$query";
    await pumpPlaces(tester, TestStore().store.picture, [place]);

    Future<List<String>> press(
      String words,
      TargetPlatform platform, {
      List<String> refused = const [],
    }) async {
      final launcher = RecordingLauncher(refused: refused);
      UrlLauncherPlatform.instance = launcher;
      debugDefaultTargetPlatformOverride = platform;
      try {
        await tester.tap(find.text(words));
        await tester.pump();
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
      return launcher.opened;
    }

    expect(await press("rate.example", TargetPlatform.android), [place.link]);
    for (final platform in [TargetPlatform.iOS, TargetPlatform.macOS]) {
      expect(await press("Map", platform), [
        "https://maps.apple.com/?q=$query",
      ]);
    }
    expect(await press("Map", TargetPlatform.android), ["geo:0,0?q=$query"]);
    expect(await press("Map", TargetPlatform.android, refused: ["geo"]), [
      "geo:0,0?q=$query",
      web,
    ]);
    expect(await press("Map", TargetPlatform.linux), [web]);
    expect(await press("Map", TargetPlatform.windows), [web]);
  });

  testWidgets("two places to a row on a phone, and at most 6", (tester) async {
    final t = TestStore();
    await pumpPlaces(tester, t.store.picture, [
      for (var n = 0; n < 8; n++) PlaceCardView(name: "$n"),
    ], width: 300);
    final side = (300 - 12) / 2;
    expect(boxes(side), findsNWidgets(6));
  });

  testWidgets("on the fake, places show with their pictures, and a bare one", (
    tester,
  ) async {
    // The fake starts outside the test's fake clock, which would hold its
    // replies.
    final started = await tester.runAsync(() async {
      // Start awake so boot time stays out of the streamed reply's budget.
      final store = startFake("connections_none");
      await until(() => store.session.value is ReadySessionView);

      // The last card of places, once it has `count` of them.
      Future<List<PlaceCardView>> shown(String text, int count) async {
        List<PlaceCardView>? last() => [
          for (final key in store.blocks.keys)
            if (store.blocks[key].value.content
                case final PlacesBlockContent places)
              places.places,
        ].lastOrNull;
        store.dispatch(SendIntent(text: text));
        await until(() => last()?.length == count);
        return last()!;
      }

      final full = await shown("Find places to play tennis", 6);
      final bare = await shown("Bare places, please", 1);
      return (store, full, bare);
    });
    final (store, full, bare) = started!;

    // Each has a picture from the fake's blobs, its page and a map.
    await pumpPlaces(tester, store.picture, full);
    expect(boxes(176), findsNWidgets(6));
    await drawUntil(tester, () => find.byType(Image).evaluate().length == 6);
    expect(find.text("Map"), findsNWidgets(6));

    await pumpPlaces(tester, store.picture, bare);
    expect(boxes(176), findsOneWidget);
    expect(find.text(bare.single.name), findsOneWidget);
    expect(find.byType(Image), findsNothing);
    expect(find.byType(InkWell), findsNothing);
  });

  testWidgets("an order's steps are marked, and said in words", (tester) async {
    final semantics = tester.ensureSemantics();
    Future<List<String>> marks(OrderStage stage) async {
      await pumpOrder(tester, order(stage));
      return [
        for (final mark in ["●", "○"]) "${find.text(mark).evaluate().length}",
      ];
    }

    expect(await marks(OrderStage.ordered), ["1", "3"]);
    expect(find.bySemanticsLabel("Stage: Ordered"), findsOneWidget);
    expect(await marks(OrderStage.shipped), ["2", "2"]);
    expect(await marks(OrderStage.outForDelivery), ["3", "1"]);
    expect(find.bySemanticsLabel("Stage: Out for delivery"), findsOneWidget);
    expect(await marks(OrderStage.delivered), ["4", "0"]);
    expect(find.text("Arrived"), findsOneWidget);
    // Delayed or cancelled is said in place of the row.
    expect(await marks(OrderStage.delayed), ["0", "0"]);
    expect(find.text("Delayed"), findsOneWidget);
    expect(await marks(OrderStage.cancelled), ["0", "0"]);
    expect(find.text("Cancelled"), findsOneWidget);
    expect(find.bySemanticsLabel("Order from Mug Shop"), findsOneWidget);
    semantics.dispose();
  });

  testWidgets("an order shows what the shop said, and its link", (
    tester,
  ) async {
    final launcher = RecordingLauncher();
    final was = UrlLauncherPlatform.instance;
    UrlLauncherPlatform.instance = launcher;
    addTearDown(() => UrlLauncherPlatform.instance = was);
    const link = "https://shop.example/orders/1";
    await pumpOrder(
      tester,
      order(
        OrderStage.shipped,
        link: link,
        items: [for (var n = 1; n <= 7; n++) "Mug $n"],
        tracking: "1Z999",
      ),
    );
    for (final words in ["Order MS-1", "\$30.00", "Dec 3", "UPS", "Today"]) {
      expect(find.text(words), findsOneWidget);
    }
    expect(find.text("• Mug 6"), findsOneWidget);
    expect(find.text("• Mug 7"), findsNothing);
    // The tracking number can be selected and copied.
    expect(find.widgetWithText(SelectableText, "1Z999"), findsOneWidget);
    await tester.tap(find.text("Track order"));
    expect(launcher.opened, [link]);

    await pumpOrder(tester, order(OrderStage.delivered, link: link));
    expect(find.text("View order"), findsOneWidget);
    await pumpOrder(
      tester,
      order(OrderStage.shipped, link: "javascript:alert(1)"),
    );
    expect(find.text("Track order"), findsNothing);
  });
}
