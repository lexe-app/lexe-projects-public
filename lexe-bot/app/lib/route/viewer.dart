// A message's pictures, one at a time, over the chat.

import 'dart:async' show unawaited;
import 'dart:math' show max;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show AttachmentView;
import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:lexe_bot/style.dart' show Fonts, FontsOf, LxIcons, Space;
import 'package:lexe_bot/widget/attached.dart'
    show AttachedImage, AttachedPictures;
import 'package:lexe_bot/widget/components.dart' show Spinner, isDesktop;

/// Opens the viewer on `files`, a message's pictures, at the one at `at`.
/// Gives the place of the one it showed last, once it closes.
Future<int> openViewer(
  BuildContext context, {
  required List<AttachmentView> files,
  required int at,
  required ValueNotifier<Set<int>> failed,
  required AttachedPictures pictures,
}) async {
  // Keep the selection in the message's coordinates while thumbnails load.
  var last = at;
  final bytes = <AttachmentView, Future<Uint8List>>{};
  // An opaque page also pauses the chat behind it. The chat then reports
  // replies as unseen until a pane is visible again.
  final pageKeys = [for (final _ in files) GlobalKey()];
  await Navigator.of(context, rootNavigator: true).push(
    PageRouteBuilder<void>(
      fullscreenDialog: true,
      transitionDuration: const Duration(milliseconds: 200),
      reverseTransitionDuration: const Duration(milliseconds: 200),
      transitionsBuilder: (_, animation, _, child) =>
          FadeTransition(opacity: animation, child: child),
      pageBuilder: (context, _, _) => ListenableBuilder(
        listenable: Listenable.merge([failed, pictures.closed]),
        builder: (context, _) {
          final places = [
            for (var i = 0; i < files.length; i++)
              if (!failed.value.contains(i)) i,
          ];
          if (places.isEmpty || pictures.closed.value) {
            // A different dialog may have opened above the viewer.
            final route = ModalRoute.of(context)!;
            WidgetsBinding.instance.addPostFrameCallback((_) {
              if (route.isActive) route.navigator!.removeRoute(route);
            });
            return const SizedBox.shrink();
          }
          if (!places.contains(last)) {
            last = places.firstWhere(
              (i) => i > last,
              orElse: () => places.last,
            );
          }
          final visible = [for (final place in places) files[place]];
          return PictureViewer(
            pageKeys: [for (final place in places) pageKeys[place]],
            files: visible,
            start: places.indexOf(last),
            onChanged: (place) => last = places[place],
            bytes: bytes,
            pictures: pictures,
          );
        },
      ),
    ),
  );
  // A pop completes before the reverse animation disposes the pages.
  for (final request in bytes.values) {
    pictures.thumbnails.cancel(request);
  }
  return last;
}

/// A message's pictures, one at a time, each fitted to the screen. Its bar
/// names the picture, says which of how many it is, and saves or shares it,
/// or closes. A pinch or a double tap zooms. A swipe, an arrow key, or on a
/// desktop a button at the side, goes to the next or the one before. Escape
/// closes it.
class PictureViewer extends StatefulWidget {
  const PictureViewer({
    super.key,
    required this.files,
    required this.pageKeys,
    required this.start,
    required this.onChanged,
    required this.bytes,
    required this.pictures,
  });

  final List<AttachmentView> files;
  final List<GlobalKey> pageKeys;

  final int start;
  final ValueChanged<int> onChanged;

  /// The displayed original and at most one adjacent page.
  final Map<AttachmentView, Future<Uint8List>> bytes;
  final AttachedPictures pictures;

  @override
  State<PictureViewer> createState() => _PictureViewerState();
}

class _PictureViewerState extends State<PictureViewer> {
  late int shown = this.widget.start;
  late PageController pages = PageController(
    initialPage: this.shown,
    keepPage: false,
  );

  // A rebuild keeps the same attempt, even on failure. A revisit retries.
  final Set<AttachmentView> retry = {};

  /// Whether the picture shown is zoomed in, when a swipe pans it.
  bool zoomed = false;

  @override
  void didUpdateWidget(PictureViewer oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (listEquals(oldWidget.pageKeys, this.widget.pageKeys)) return;
    for (final file in this.widget.bytes.keys.toList()) {
      if (!this.widget.files.contains(file)) this.discard(file);
    }
    // Reset just the page positions. Keep the selected photo's transform
    // and the bar's keyboard focus while its neighbors change.
    final previous = oldWidget.pageKeys[this.shown];
    this.shown = this.widget.start;
    if (this.widget.pageKeys[this.shown] != previous) this.zoomed = false;
    this.pages.dispose();
    this.pages = PageController(initialPage: this.shown, keepPage: false);
  }

  @override
  void dispose() {
    for (final file in this.widget.bytes.keys.toList()) {
      this.discard(file);
    }
    this.pages.dispose();
    super.dispose();
  }

  void discard(AttachmentView file) {
    this.retry.remove(file);
    final request = this.widget.bytes.remove(file);
    if (request != null) this.widget.pictures.thumbnails.cancel(request);
  }

  Future<Uint8List> bytesOf(AttachmentView file) {
    final bytes = this.widget.bytes;
    final kept = bytes[file];
    if (kept != null) return kept;
    // Retrying the selected page leaves its still visible neighbor in place.
    if (bytes.length == 2) {
      final shown = this.widget.files[this.shown];
      this.discard(bytes.keys.firstWhere((other) => other != shown));
    }
    final pictures = this.widget.pictures;
    final route = ModalRoute.of(this.context)!;
    final request = pictures.thumbnails.load(
      file,
      current: () => route.isActive && !pictures.closed.value,
    );
    bytes[file] = request;
    unawaited(
      request.then<void>(
        (_) {},
        onError: (Object error) {
          if (bytes[file] == request) this.retry.add(file);
        },
      ),
    );
    return request;
  }

  /// Whether there is a picture `by` pictures on.
  bool canGo(int by) {
    final to = this.shown + by;
    return to >= 0 && to < this.widget.files.length;
  }

  /// Goes `by` pictures on, if there is one there.
  void go(int by) {
    if (!this.canGo(by)) return;
    unawaited(
      this.pages.animateToPage(
        this.shown + by,
        duration: const Duration(milliseconds: 200),
        curve: Curves.easeOut,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final files = this.widget.files;
    final at = this.shown;
    final file = files[at];
    final original = this.bytesOf(file);
    final name = nameOf(file);
    final close = Navigator.of(context).pop;

    final bar = Padding(
      padding: const EdgeInsets.fromLTRB(
        Space.s400,
        Space.s100,
        Space.s200,
        Space.s100,
      ),
      child: Row(
        children: [
          Expanded(
            child: Semantics(
              header: true,
              child: Text(
                name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: context.fonts.fontUI.copyWith(
                  color: Colors.white,
                  fontSize: Fonts.size300,
                  fontVariations: [context.fonts.weightMedium],
                ),
              ),
            ),
          ),
          if (files.length > 1) ...[
            const SizedBox(width: Space.s300),
            ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: MediaQuery.sizeOf(context).width / 3,
              ),
              child: FittedBox(
                fit: BoxFit.scaleDown,
                child: Text(
                  "${at + 1} of ${files.length}",
                  style: context.fonts.fontUI.copyWith(
                    color: Colors.white70,
                    fontSize: Fonts.size200,
                    fontFeatures: [Fonts.featTabularNumbers],
                  ),
                ),
              ),
            ),
          ],
          const SizedBox(width: Space.s200),
          // A desktop saves where the user chooses, a phone through the
          // share sheet, as every download does.
          FutureBuilder(
            key: ObjectKey(original),
            future: original,
            builder: (context, snapshot) => IconButton(
              tooltip: isDesktop ? "Save" : "Share",
              onPressed: snapshot.hasData
                  ? () => unawaited(
                      this.widget.pictures.save(name, snapshot.requireData),
                    )
                  : null,
              color: Colors.white,
              disabledColor: Colors.white38,
              icon: Icon(isDesktop ? LxIcons.download : LxIcons.share),
            ),
          ),
          IconButton(
            tooltip: "Close",
            autofocus: true,
            onPressed: close,
            color: Colors.white,
            icon: const Icon(LxIcons.close),
          ),
        ],
      ),
    );

    final stage = PageView.builder(
      key: ObjectKey(this.pages),
      controller: this.pages,
      physics: this.zoomed ? const NeverScrollableScrollPhysics() : null,
      itemCount: files.length,
      onPageChanged: (place) => this.setState(() {
        if (this.retry.contains(files[place])) this.discard(files[place]);
        this.shown = place;
        this.widget.onChanged(place);
        this.zoomed = false;
      }),
      itemBuilder: (context, place) => _Page(
        key: this.widget.pageKeys[place],
        file: files[place],
        bytes: place == at ? original : this.bytesOf(files[place]),
        closed: this.widget.pictures.closed,
        onZoom: (zoomed) => this.setState(() => this.zoomed = zoomed),
      ),
    );

    // Side buttons for a desktop or a screen reader.
    Widget side(int by) => Align(
      alignment: by < 0 ? Alignment.centerLeft : Alignment.centerRight,
      child: Padding(
        padding: const EdgeInsets.all(Space.s200),
        child: IconButton.filledTonal(
          tooltip: by < 0 ? "Previous picture" : "Next picture",
          onPressed: this.canGo(by) ? () => this.go(by) : null,
          icon: Icon(by < 0 ? LxIcons.chevronLeft : LxIcons.chevronRight),
        ),
      ),
    );

    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): close,
        const SingleActivator(LogicalKeyboardKey.arrowLeft): () => this.go(-1),
        const SingleActivator(LogicalKeyboardKey.arrowRight): () => this.go(1),
      },
      child: Semantics(
        scopesRoute: true,
        namesRoute: true,
        explicitChildNodes: true,
        label: name,
        child: Material(
          color: Colors.black,
          child: SafeArea(
            child: Column(
              children: [
                bar,
                Expanded(
                  child: Stack(
                    children: [
                      Positioned.fill(child: stage),
                      if ((isDesktop ||
                              MediaQuery.accessibleNavigationOf(context)) &&
                          files.length > 1) ...[
                        side(-1),
                        side(1),
                      ],
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// A picture's name, or for one without, "picture" and its type's
/// extension, which a save keeps.
String nameOf(AttachmentView file) =>
    file.name ??
    switch (file.mediaType.split("/").last) {
      "jpeg" => "picture.jpg",
      final type => "picture.$type",
    };

/// One picture of the viewer, fitted to the screen, which a pinch or a double
/// tap zooms: a spinner while it loads, or why it can't show.
class _Page extends StatefulWidget {
  const _Page({
    super.key,
    required this.file,
    required this.bytes,
    required this.closed,
    required this.onZoom,
  });

  final AttachmentView file;
  final Future<Uint8List> bytes;
  final ValueNotifier<bool> closed;

  /// Told whether the picture is zoomed in, as a zoom ends.
  final ValueChanged<bool> onZoom;

  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> {
  final TransformationController zoom = TransformationController();

  /// Where the double tap that zooms fell.
  Offset tappedAt = Offset.zero;

  @override
  void dispose() {
    this.zoom.dispose();
    super.dispose();
  }

  bool get zoomed => this.zoom.value.getMaxScaleOnAxis() > 1.01;

  /// Zooms in on where the double tap fell, or back out.
  void toggleZoom() {
    const scale = 2.5;
    final at = this.tappedAt;
    this.zoom.value = this.zoomed
        ? Matrix4.identity()
        : (Matrix4.diagonal3Values(scale, scale, 1)
            ..setTranslationRaw(-at.dx * (scale - 1), -at.dy * (scale - 1), 0));
    this.widget.onZoom(this.zoomed);
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      // Decoded at twice the screen's size, for a zoom to stay sharp.
      final screen = max(constraints.maxWidth, constraints.maxHeight);
      final px = (2 * screen * MediaQuery.devicePixelRatioOf(context)).ceil();
      final attempt = this.widget.bytes;
      final route = ModalRoute.of(context)!;
      final image = AttachedImage(
        id: attempt,
        px: px,
        bytes: () => attempt,
        current: () =>
            this.mounted &&
            !this.widget.closed.value &&
            route.isActive &&
            this.widget.bytes == attempt,
      );
      return GestureDetector(
        onDoubleTapDown: (details) => this.tappedAt = details.localPosition,
        onDoubleTap: this.toggleZoom,
        child: InteractiveViewer(
          transformationController: this.zoom,
          maxScale: 4,
          onInteractionEnd: (_) => this.widget.onZoom(this.zoomed),
          child: Padding(
            padding: const EdgeInsets.fromLTRB(
              Space.s200,
              Space.s200,
              Space.s200,
              Space.s600,
            ),
            child: Center(
              child: Image(
                key: ObjectKey(attempt),
                image: image,
                fit: BoxFit.contain,
                semanticLabel: nameOf(this.widget.file),
                frameBuilder: (_, child, frame, _) => frame == null
                    ? const Spinner(size: 24, color: Colors.white)
                    : child,
                errorBuilder: (_, _, _) => Text(
                  "This picture can't be shown.",
                  style: context.fonts.fontUI.copyWith(color: Colors.white70),
                ),
              ),
            ),
          ),
        ),
      );
    },
  );
}
