// The cards of products, of places and of an order that the agent showed. A
// product's or place's picture is drawn from bytes the store downloaded, as a
// picture is.

import 'dart:async' show unawaited;
import 'dart:math' as math;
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
        RatingView;
import 'package:collection/collection.dart' show IterableExtension;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show PlatformException;
import 'package:intl/intl.dart' show NumberFormat;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/markdown.dart' show openLink, pageLink;
import 'package:lexe_bot/widget/pictures.dart' show LoadPicture, fitted;
import 'package:url_launcher/url_launcher.dart' as url_launcher;

/// The most cards, and the most items of an order, drawn, as the core
/// gives.
const int _max = 6;

/// A product or place card's width, in logical pixels, unless two to a row
/// is less.
const double _width = 176;

/// The products the agent showed, in a wrapping row of cards of one size,
/// two to a row on a phone.
class ProductsCard extends StatelessWidget {
  const ProductsCard({super.key, required this.products, required this.load});

  final ProductsBlockContent products;
  final LoadPicture load;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final width = math.min(_width, (constraints.maxWidth - Space.s300) / 2);
      return Semantics(
        container: true,
        label: "Products",
        child: Wrap(
          spacing: Space.s300,
          runSpacing: Space.s300,
          children: [
            for (final product in this.products.products.take(_max))
              _Product(product: product, width: width, load: this.load),
          ],
        ),
      );
    },
  );
}

/// A product the agent showed: its picture's box, then its name, price,
/// shop and note. The card is one link to its page, opened as a reply's
/// link is, named by its name, price and shop.
class _Product extends StatelessWidget {
  const _Product({
    required this.product,
    required this.width,
    required this.load,
  });

  final ProductView product;
  final double width;
  final LoadPicture load;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final product = this.product;
    final small = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      height: 1.35,
    );

    final card = Container(
      width: this.width,
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _PictureBox(
            file: product.picture,
            width: this.width,
            load: this.load,
          ),
          Padding(
            padding: const EdgeInsets.all(Space.s300),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: Space.s100,
              children: [
                Text(
                  product.name,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: small.copyWith(color: p.foreground),
                ),
                if (product.price case final price?)
                  Text(
                    price,
                    style: small.copyWith(
                      color: p.foreground,
                      fontSize: Fonts.size300,
                      fontVariations: [context.fonts.weightSemiBold],
                    ),
                  ),
                if (product.shop case final shop?)
                  Text(shop, style: small.copyWith(color: p.fgSecondary)),
                if (product.note case final note?)
                  Text(note, style: small.copyWith(color: p.foreground)),
              ],
            ),
          ),
        ],
      ),
    );

    final link = pageLink(product.link);
    void open() => unawaited(openLink(link!));
    final name = [product.name, ?product.price, ?product.shop].join(", ");
    // One node, named by its name, price and shop.
    return Semantics(
      container: true,
      link: link != null,
      label: name,
      onTap: link == null ? null : open,
      excludeSemantics: true,
      child: link == null
          ? card
          : InkWell(
              onTap: open,
              borderRadius: BorderRadius.circular(LxRadius.r300),
              child: card,
            ),
    );
  }
}

/// A card's picture, in a box `width` a side: quiet while it downloads,
/// where there is none, and where it can't be drawn.
class _PictureBox extends StatefulWidget {
  const _PictureBox({
    required this.file,
    required this.width,
    required this.load,
  });

  final AttachmentView? file;
  final double width;
  final LoadPicture load;

  @override
  State<_PictureBox> createState() => _PictureBoxState();
}

class _PictureBoxState extends State<_PictureBox> {
  late Future<Uint8List>? data = this.picture();

  Future<Uint8List>? picture() {
    final file = this.widget.file;
    return file == null ? null : this.widget.load(file);
  }

  @override
  void didUpdateWidget(_PictureBox old) {
    super.didUpdateWidget(old);
    if (old.file?.hash != this.widget.file?.hash) this.data = this.picture();
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final width = this.widget.width;
    // A picture is decoded at most to its box's size in the device's pixels.
    final px = (width * MediaQuery.devicePixelRatioOf(context)).ceil();

    final data = this.data;
    return Container(
      width: width,
      height: width,
      decoration: BoxDecoration(
        color: p.sunken,
        border: Border(bottom: BorderSide(color: p.border)),
      ),
      child: data == null
          ? null
          : FutureBuilder(
              future: data,
              builder: (context, data) => switch (data) {
                AsyncSnapshot(:final data?) => Image(
                  image: fitted(data, px),
                  fit: BoxFit.contain,
                  excludeFromSemantics: true,
                  errorBuilder: (_, _, _) => const SizedBox.shrink(),
                ),
                _ => const SizedBox.shrink(),
              },
            ),
    );
  }
}

/// Place cards share a height within each row so their links line up.
class PlaceCards extends StatelessWidget {
  const PlaceCards({super.key, required this.places, required this.load});

  final PlacesBlockContent places;
  final LoadPicture load;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      const gap = Space.s300;
      final available = constraints.maxWidth;
      final width = math.min(_width, (available - gap) / 2);
      final perRow = ((available + gap) / (_width + gap))
          .clamp(2, _max)
          .floor();
      final places = this.places.places.take(_max);

      return Semantics(
        container: true,
        label: "Places",
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: gap,
          children: [
            for (final row in places.slices(perRow))
              IntrinsicHeight(
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: gap,
                  children: [
                    for (final place in row)
                      _PlaceCard(place: place, width: width, load: this.load),
                  ],
                ),
              ),
          ],
        ),
      );
    },
  );
}

/// A place with separate links to its source and a map.
class _PlaceCard extends StatelessWidget {
  const _PlaceCard({
    required this.place,
    required this.width,
    required this.load,
  });

  final PlaceCardView place;
  final double width;
  final LoadPicture load;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final place = this.place;
    final small = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      height: 1.35,
    );
    final plain = small.copyWith(color: p.foreground);
    final quiet = small.copyWith(color: p.fgSecondary);

    final page = place.link == null ? null : pageLink(place.link!);
    final host = page == null ? null : _host(page);
    final address = place.address;
    final hasLinks = host != null || address != null;
    final rating = place.rating == null ? null : _rating(place.rating!);

    Widget link(String text, String label, VoidCallback open) => Semantics(
      container: true,
      link: true,
      label: label,
      onTap: open,
      excludeSemantics: true,
      child: InkWell(
        onTap: open,
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.s200),
          child: Text(
            text,
            style: quiet.copyWith(decoration: TextDecoration.underline),
          ),
        ),
      ),
    );

    final card = Container(
      width: this.width,
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _PictureBox(file: place.picture, width: this.width, load: this.load),
          Padding(
            padding: EdgeInsets.fromLTRB(
              Space.s300,
              Space.s300,
              Space.s300,
              hasLinks ? 0 : Space.s300,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: Space.s100,
              children: [
                Text(
                  place.name,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: plain,
                ),
                if (place.kind case final kind?) Text(kind, style: quiet),
                if (rating != null)
                  Text("★ $rating", semanticsLabel: rating, style: plain),
                if (place.hours case final hours?) Text(hours, style: plain),
                if (address != null) Text(address, style: quiet),
                if (place.note case final note?) Text(note, style: plain),
              ],
            ),
          ),
          if (hasLinks) ...[
            const Spacer(),
            Padding(
              padding: const EdgeInsets.only(
                left: Space.s300,
                right: Space.s300,
                bottom: Space.s100,
              ),
              child: Wrap(
                spacing: Space.s300,
                children: [
                  if (host != null)
                    link(
                      host,
                      "${place.name} on $host",
                      () => unawaited(openLink(page!)),
                    ),
                  if (address != null)
                    link(
                      "Map",
                      "${place.name} on a map",
                      () => unawaited(_openMap(place.name, address)),
                    ),
                ],
              ),
            ),
          ],
        ],
      ),
    );
    return Semantics(container: true, child: card);
  }
}

/// A page's host, without a leading "www.".
String _host(String page) =>
    Uri.parse(page).host.replaceFirst(RegExp(r"^www\."), "");

/// For example, "4.6 (1,204) · Rate It" or "4.6 · Rate It".
String _rating(RatingView rating) {
  final count = rating.count == null
      ? ""
      : " (${NumberFormat.decimalPattern("en").format(rating.count)})";
  return "${rating.score}$count · ${rating.by}";
}

/// Opens Apple Maps' address on iOS and macOS. Android tries a `geo:`
/// address first, then uses the same web search as other platforms.
Future<void> _openMap(String name, String address) async {
  final query = Uri.encodeComponent("$name, $address");
  switch (defaultTargetPlatform) {
    case TargetPlatform.iOS || TargetPlatform.macOS:
      return openLink("https://maps.apple.com/?q=$query");
    case TargetPlatform.android:
      try {
        final opened = await url_launcher.launchUrl(
          Uri.parse("geo:0,0?q=$query"),
          mode: url_launcher.LaunchMode.externalApplication,
        );
        if (opened) return;
      } on PlatformException {
        // Android throws ACTIVITY_NOT_FOUND when no app handles geo:.
      }
    case _:
      break;
  }
  await openLink("https://www.google.com/maps/search/?api=1&query=$query");
}

/// The steps an order goes through, in order, each with its word.
const List<(OrderStage, String)> _steps = [
  (OrderStage.ordered, "Ordered"),
  (OrderStage.shipped, "Shipped"),
  (OrderStage.outForDelivery, "Out for delivery"),
  (OrderStage.delivered, "Delivered"),
];

/// An order the agent showed, as it stood then: its shop and number, a row
/// of its steps, each a mark and a word, those reached marked, or in their
/// place that it is delayed or cancelled; then what the shop said of it,
/// and its link.
class OrderCard extends StatelessWidget {
  const OrderCard({super.key, required this.order});

  final OrderBlockContent order;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final order = this.order.order;
    final small = context.fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      color: p.foreground,
      height: 1.35,
    );
    final strong = small.copyWith(
      fontVariations: [context.fonts.weightSemiBold],
    );
    final quiet = small.copyWith(color: p.fgSecondary);

    final stopped = switch (order.stage) {
      OrderStage.delayed => "Delayed",
      OrderStage.cancelled => "Cancelled",
      _ => null,
    };
    final link = order.link == null ? null : pageLink(order.link!);
    final tracks = const [
      OrderStage.shipped,
      OrderStage.outForDelivery,
      OrderStage.delayed,
    ].contains(order.stage);

    // What the shop said of it, each fact's name beside it.
    final facts = [
      if (order.total case final total?) ("Total", Text(total, style: small)),
      if (order.placed case final placed?)
        ("Placed", Text(placed, style: small)),
      if (order.arrives case final arrives?)
        (
          order.stage == OrderStage.delivered ? "Arrived" : "Arrives",
          Text(arrives, style: small),
        ),
      if (order.carrier case final carrier?)
        ("Carrier", Text(carrier, style: small)),
      if (order.tracking case final tracking?)
        (
          "Tracking",
          SelectableText(
            tracking,
            style: Fonts.fontMono.copyWith(
              fontSize: Fonts.size200,
              color: p.foreground,
            ),
          ),
        ),
    ];

    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: "Order from ${order.shop}",
      child: Container(
        constraints: const BoxConstraints(maxWidth: 416),
        decoration: BoxDecoration(
          color: p.surface,
          borderRadius: BorderRadius.circular(LxRadius.r300),
          border: Border.all(color: p.border),
        ),
        padding: const EdgeInsets.all(Space.s400),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: Space.s300,
          children: [
            Wrap(
              spacing: Space.s300,
              runSpacing: Space.s100,
              crossAxisAlignment: WrapCrossAlignment.end,
              children: [
                Text(
                  order.shop,
                  style: strong.copyWith(fontSize: Fonts.size300),
                ),
                if (order.number case final number?)
                  Text("Order $number", style: quiet),
              ],
            ),
            if (stopped != null)
              Text(stopped, style: strong)
            else
              _Steps(order: order, small: small, strong: strong),
            if (order.items.isNotEmpty)
              Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: Space.s100,
                children: [
                  for (final item in order.items.take(_max))
                    Text("• $item", style: small),
                ],
              ),
            if (facts.isNotEmpty)
              Table(
                columnWidths: const {
                  0: IntrinsicColumnWidth(),
                  1: FlexColumnWidth(),
                },
                children: [
                  for (final (name, value) in facts)
                    TableRow(
                      children: [
                        Padding(
                          padding: const EdgeInsets.only(
                            right: Space.s300,
                            bottom: Space.s100,
                          ),
                          child: Text(name, style: quiet),
                        ),
                        value,
                      ],
                    ),
                ],
              ),
            if (link != null)
              Semantics(
                link: true,
                child: InkWell(
                  onTap: () => unawaited(openLink(link)),
                  child: Text(
                    tracks ? "Track order" : "View order",
                    style: small.copyWith(
                      color: p.link,
                      fontVariations: [context.fonts.weightMedium],
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// An order's steps, in a row, each a mark and a word, those up to its
/// stage marked; read as its stage, in words.
class _Steps extends StatelessWidget {
  const _Steps({
    required this.order,
    required this.small,
    required this.strong,
  });

  final OrderView order;
  final TextStyle small;
  final TextStyle strong;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final reached = _steps.indexWhere((step) => step.$1 == this.order.stage);
    return Semantics(
      container: true,
      label: "Stage: ${_steps[reached].$2}",
      excludeSemantics: true,
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: Space.s200,
        children: [
          for (final (index, (_, word)) in _steps.indexed)
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                spacing: Space.s100,
                children: [
                  Text(
                    index <= reached ? "●" : "○",
                    style: this.small.copyWith(
                      color: index <= reached ? p.foreground : p.fgTertiary,
                    ),
                  ),
                  Text(
                    word,
                    style: switch (index) {
                      _ when index == reached => this.strong,
                      _ when index < reached => this.small,
                      _ => this.small.copyWith(color: p.fgSecondary),
                    },
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}
