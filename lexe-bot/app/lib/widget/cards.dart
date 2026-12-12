// The cards of products and of an order that the agent showed. A product's
// picture is drawn from bytes the store downloaded, as a picture is.

import 'dart:async' show unawaited;
import 'dart:math' as math;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        OrderBlockContent,
        OrderStage,
        OrderView,
        ProductView,
        ProductsBlockContent;
import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart' show Fonts, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/markdown.dart' show openLink, pageLink;
import 'package:lexe_bot/widget/pictures.dart' show LoadPicture, fitted;

/// The most cards, and the most items of an order, drawn, as the core
/// gives.
const int _max = 6;

/// A product card's width, in logical pixels, unless two to a row is less.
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

/// A product the agent showed: its picture's box, quiet while it downloads
/// and where there is none, then its name, price, shop and note. The card
/// is one link to its page, opened as a reply's link is, named by its name,
/// price and shop.
class _Product extends StatefulWidget {
  const _Product({
    required this.product,
    required this.width,
    required this.load,
  });

  final ProductView product;
  final double width;
  final LoadPicture load;

  @override
  State<_Product> createState() => _ProductState();
}

class _ProductState extends State<_Product> {
  late Future<Uint8List>? data = this.picture();

  Future<Uint8List>? picture() {
    final file = this.widget.product.picture;
    return file == null ? null : this.widget.load(file);
  }

  @override
  void didUpdateWidget(_Product old) {
    super.didUpdateWidget(old);
    if (old.product.picture?.hash != this.widget.product.picture?.hash) {
      this.data = this.picture();
    }
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final product = this.widget.product;
    final width = this.widget.width;
    // A picture is decoded at most to its box's size in the device's pixels.
    final px = (width * MediaQuery.devicePixelRatioOf(context)).ceil();
    final small = Fonts.fontUI.copyWith(fontSize: Fonts.size200, height: 1.35);

    // One that can't be drawn keeps the quiet box.
    final data = this.data;
    final picture = data == null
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
          );

    final card = Container(
      width: width,
      clipBehavior: Clip.antiAlias,
      decoration: BoxDecoration(
        color: p.surface,
        borderRadius: BorderRadius.circular(LxRadius.r300),
        border: Border.all(color: p.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Container(
            width: width,
            height: width,
            decoration: BoxDecoration(
              color: p.sunken,
              border: Border(bottom: BorderSide(color: p.border)),
            ),
            child: picture,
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
                      fontVariations: const [Fonts.weightSemiBold],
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
    final small = Fonts.fontUI.copyWith(
      fontSize: Fonts.size200,
      color: p.foreground,
      height: 1.35,
    );
    final strong = small.copyWith(fontVariations: const [Fonts.weightSemiBold]);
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
                      fontVariations: const [Fonts.weightMedium],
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
                      _ => this.small.copyWith(color: p.fgTertiary),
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
