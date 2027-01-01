// The pictures that `show_pictures` showed, each drawn from bytes the store
// downloaded, never from an address outside, as products' are.

import 'dart:async' show unawaited;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show AttachmentView, PictureView, PicturesBlockContent;
import 'package:flutter/material.dart';
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/markdown.dart' show openLink, pageLink;

/// Picture `file`'s bytes: [ClientStore.picture].
typedef LoadPicture = Future<Uint8List> Function(AttachmentView file);

/// The pictures the agent showed, in a wrapping row of boxes of one size,
/// each with its caption under it.
class PicturesCard extends StatelessWidget {
  const PicturesCard({super.key, required this.pictures, required this.load});

  final PicturesBlockContent pictures;
  final LoadPicture load;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    label: "Pictures",
    child: Wrap(
      spacing: Space.s300,
      runSpacing: Space.s300,
      children: [
        for (final (index, picture) in this.pictures.pictures.indexed)
          _Picture(picture: picture, n: index + 1, load: this.load),
      ],
    ),
  );
}

/// A box's side, in logical pixels.
const double _side = 160;

/// A picture's bytes, `data`, decoded at most to fit a box of `px` device
/// pixels a side, keeping its shape.
ImageProvider fitted(Uint8List data, int px) => ResizeImage(
  MemoryImage(data),
  width: px,
  height: px,
  policy: ResizeImagePolicy.fit,
  allowUpscaling: false,
);

/// A picture the agent showed: a quiet box while it downloads, then the
/// picture, kept to its shape; its caption alone if it can't be drawn. One
/// with a link opens it as a reply's link does.
class _Picture extends StatefulWidget {
  const _Picture({required this.picture, required this.n, required this.load});

  final PictureView picture;

  /// Its place in the card, from 1.
  final int n;
  final LoadPicture load;

  @override
  State<_Picture> createState() => _PictureState();
}

class _PictureState extends State<_Picture> {
  late Future<Uint8List> data = this.widget.load(this.widget.picture.file);

  @override
  void didUpdateWidget(_Picture old) {
    super.didUpdateWidget(old);
    if (old.picture.file.hash != this.widget.picture.file.hash) {
      this.data = this.widget.load(this.widget.picture.file);
    }
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final picture = this.widget.picture;
    final caption = picture.caption;
    final alt = caption ?? "Picture ${this.widget.n}";
    // A picture is decoded at most to its box's size in the device's pixels.
    final px = (_side * MediaQuery.devicePixelRatioOf(context)).ceil();

    // The box, if any, and the caption under it, which the box already says
    // unless there is none.
    Widget tile(Widget? box) => SizedBox(
      width: _side,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (box != null)
            Container(
              width: _side,
              height: _side,
              clipBehavior: Clip.antiAlias,
              decoration: BoxDecoration(
                color: p.sunken,
                borderRadius: BorderRadius.circular(LxRadius.r300),
                border: Border.all(color: p.border),
              ),
              child: box,
            ),
          if (caption != null)
            Padding(
              padding: const EdgeInsets.only(top: Space.s100),
              child: ExcludeSemantics(
                excluding: box != null,
                child: Text(
                  caption,
                  style: context.fonts.fontUI.copyWith(
                    color: p.fgSecondary,
                    fontSize: Fonts.size100,
                  ),
                ),
              ),
            ),
        ],
      ),
    );

    final drawn = FutureBuilder(
      future: this.data,
      builder: (context, data) => switch (data) {
        AsyncSnapshot(:final data?) => Image(
          image: fitted(data, px),
          fit: BoxFit.contain,
          semanticLabel: alt,
          frameBuilder: (_, image, _, _) => tile(image),
          errorBuilder: (_, _, _) => tile(null),
        ),
        AsyncSnapshot(hasError: true) => tile(null),
        _ => tile(
          Semantics(image: true, label: alt, child: const SizedBox.expand()),
        ),
      },
    );

    final link = picture.link == null ? null : pageLink(picture.link!);
    // Each picture is one node, which says its caption, else its place.
    return Semantics(
      container: true,
      link: link != null,
      child: link == null
          ? drawn
          : InkWell(
              onTap: () => unawaited(openLink(link)),
              borderRadius: BorderRadius.circular(LxRadius.r300),
              child: drawn,
            ),
    );
  }
}
