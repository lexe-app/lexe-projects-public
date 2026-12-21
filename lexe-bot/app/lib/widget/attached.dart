// The pictures that messages carry: drawn small where their chips would be,
// each a button that opens the viewer.

import 'dart:async' show Completer, scheduleMicrotask, unawaited;
import 'dart:math' show max, min, sqrt;
import 'dart:typed_data' show Uint8List;
import 'dart:ui' as ui;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show attachedPictureHead, isAttachedPicture;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show AttachmentView;
import 'package:flutter/foundation.dart' show SynchronousFuture;
import 'package:flutter/material.dart';
import 'package:lexe_bot/route/viewer.dart' show openViewer;
import 'package:lexe_bot/style.dart' show LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/blocks.dart' show SentFileChip;
import 'package:lexe_bot/widget/pictures.dart' show LoadPicture;

/// The media types of the files drawn as pictures, as the core's check takes
/// them. Any other file shows as its chip.
const Set<String> pictureTypes = {
  "image/apng",
  "image/gif",
  "image/jpeg",
  "image/jpg",
  "image/png",
  "image/webp",
};

/// How many of a file's first bytes the core's check reads.
final int _head = attachedPictureHead();

/// Checks the header and length before handing a picture to a decoder.
bool isPicture(String mediaType, Uint8List data) {
  final head = Uint8List.sublistView(data, 0, min(data.length, _head));
  return isAttachedPicture(mediaType: mediaType, head: head, len: data.length);
}

Future<Uint8List> checkedPicture(
  String mediaType,
  Future<Uint8List> Function() read,
) async {
  final data = await read();
  if (!isPicture(mediaType, data)) {
    throw const FormatException("Not a picture this device draws");
  }
  return data;
}

/// The open chat's pictures. A dialog and its reads can outlive the row
/// that opened it, but must stop when the chat goes away.
class AttachedPictures {
  AttachedPictures({required this._save, required this.thumbnails});

  final Future<void> Function(String name, Uint8List data) _save;
  final PictureThumbnails thumbnails;
  final ValueNotifier<bool> closed = ValueNotifier(false);

  // A thumbnail can be shared across rows and chats of this account.
  Future<Uint8List> Function() reader(AttachmentView file) =>
      () => this.thumbnails.load(file);

  Future<void> save(String name, Uint8List data) async {
    if (!this.closed.value) await this._save(name, data);
  }
}

typedef _Key = (Object, int, bool);

/// Only completed first frames enter the cache. Pending requests live
/// exactly as long as their subscribers, including an open viewer.
class PictureThumbnails {
  PictureThumbnails({required this._local, required this._download});

  final Uint8List? Function(AttachmentView) _local;
  final LoadPicture? _download;
  final ImageCache cache = ImageCache()
    ..maximumSize = 64
    ..maximumSizeBytes = 64 << 20;
  final Map<_Key, _Pending> _pending = {};
  int get pendingCount => this._pending.length;
  _Pending? _localJob;
  _Pending? _remoteJob;
  bool _scheduled = false;
  bool _closed = false;

  // Losing the last listener cannot cancel a client download. Count it
  // until it settles. A second slot lets a new chat pass a stalled read.
  int _downloading = 0;
  bool get _busy => this._downloading >= 2;

  // Only originals need to wait here. Thumbnails wait in _pending.
  final Map<Future<Uint8List>, ({VoidCallback start, VoidCallback cancel})>
  _waiting = {};
  int get waitingCount => this._waiting.length;

  Future<Uint8List> load(AttachmentView file, {bool Function()? current}) {
    if (this._closed || current?.call() == false) {
      return Future.error(StateError("Picture closed"));
    }
    final local = this._local(file);
    if (local != null) return Future.value(local);
    if (!this._busy) return this._read(file);

    final result = Completer<Uint8List>();
    this._waiting[result.future] = (
      start: () => result.complete(this.load(file, current: current)),
      cancel: () => result.completeError(StateError("Picture closed")),
    );
    return result.future;
  }

  void cancel(Future<Uint8List> request) {
    this._waiting.remove(request)?.cancel();
  }

  Future<Uint8List> _read(AttachmentView file) async {
    this._downloading++;
    try {
      return await this._download!(file);
    } finally {
      this._downloading--;
      this._schedule();
    }
  }

  void clear() {
    this.cache.clear();
    this.cache.clearLiveImages();
    // Other visible drafts may still need their pending reads.
    for (final job in this._pending.values) {
      job.keep = false;
    }
  }

  void close() {
    this._closed = true;
    this.clear();
    for (final request in this._waiting.keys.toList()) {
      this.cancel(request);
    }
    for (final job in this._pending.values.toList()) {
      job.cancel();
    }
  }

  ImageStreamCompleter _thumbnail(AttachedImage image) {
    final key = (image.id, image.px, image.fill);
    if (this.cache.containsKey(key)) {
      return this.cache.putIfAbsent(
        key,
        () => throw StateError("Missing image"),
      )!;
    }
    final job = this._pending.putIfAbsent(
      key,
      () => _Pending(this, key, image),
    );
    if (this._closed) {
      job.cancel();
    } else {
      this._schedule();
    }
    return job;
  }

  void _schedule() {
    if (this._scheduled || this._closed) return;
    this._scheduled = true;
    scheduleMicrotask(this._start);
  }

  void _start() {
    this._scheduled = false;
    if (this._closed) return;
    while (!this._busy && this._waiting.isNotEmpty) {
      this._waiting.remove(this._waiting.keys.first)!.start();
    }
    // One local and one remote thumbnail at a time. A stalled network
    // must not block a picked file or the immutable bytes of an upload.
    for (final job in this._pending.values) {
      if (job == this._localJob || job == this._remoteJob) continue;
      final id = job.key.$1;
      if (id is AttachmentView && this._local(id) == null) {
        if (this._remoteJob != null || this._busy) continue;
        this._remoteJob = job;
      } else {
        if (this._localJob != null) continue;
        this._localJob = job;
      }
      unawaited(this._run(job));
      if (this._localJob != null && this._remoteJob != null) break;
    }
  }

  Future<void> _run(_Pending job) async {
    try {
      await job.run();
    } finally {
      if (job == this._localJob) this._localJob = null;
      if (job == this._remoteJob) this._remoteJob = null;
      this._schedule();
    }
  }
}

/// Sharing the stream also shares the turn. Dropping the last listener
/// removes a queued read or lets the next one pass a stalled download.
class _Pending extends ImageStreamCompleter {
  _Pending(this.owner, this.key, this._source);

  final PictureThumbnails owner;
  final _Key key;
  AttachedImage? _source;
  bool keep = true;
  final Completer<Uint8List?> _cancelled = Completer();

  void cancel() {
    if (this._source == null) return;
    this._source = null;
    this.owner._pending.remove(this.key);
    this._cancelled.complete(null);
  }

  @override
  void onDisposed() {
    this.cancel();
    super.onDisposed();
  }

  Future<void> run() async {
    final source = this._source!;
    try {
      final bytes = await Future.any([source.bytes(), this._cancelled.future]);
      if (bytes == null || this._source == null) return;
      final codec = await source.decode(
        bytes,
        PaintingBinding.instance.instantiateImageCodecWithSize,
      );
      try {
        final frame = await codec.getNextFrame();
        if (this._source == null) {
          frame.image.dispose();
          return;
        }
        if (this.keep && source.keep) {
          this.owner.cache.putIfAbsent(this.key, () => this);
        }
        this.setImage(ImageInfo(image: frame.image));
      } finally {
        codec.dispose();
      }
    } catch (error, stack) {
      if (this._source != null) {
        this.reportError(exception: error, stack: stack);
      }
    } finally {
      this.cancel();
    }
  }
}

/// The picture that `bytes` gives, decoded for `px` device pixels: to fit a
/// square of that side, keeping its shape, or with `fill`, to cover one and
/// be cropped. Only thumbnails of attached files are cached.
@immutable
final class AttachedImage extends ImageProvider<AttachedImage> {
  const AttachedImage({
    required this.id,
    required this.px,
    this.fill = false,
    required this.bytes,
    this.thumbnails,
    this.keep = true,
    this.observe,
    this.current,
  });

  /// The attachment, the file being uploaded or the viewer's read.
  final Object id;
  final int px;
  final bool fill;
  final Future<Uint8List> Function() bytes;
  final PictureThumbnails? thumbnails;
  final bool keep;
  final ValueChanged<ImageStreamCompleter>? observe;
  final bool Function()? current;

  @override
  Future<AttachedImage> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture(this);

  @override
  ImageStreamCompleter loadImage(
    AttachedImage key,
    ImageDecoderCallback decode,
  ) {
    final codec = key.bytes().then((bytes) => key.decode(bytes, decode));
    final stream = MultiFrameImageStreamCompleter(codec: codec, scale: 1);
    // A page can be dismissed before its codec arrives.
    final handle = stream.keepAlive();
    stream.addEphemeralErrorListener((_, _) {});
    codec.whenComplete(handle.dispose).ignore();
    return stream;
  }

  Future<ui.Codec> decode(Uint8List data, ImageDecoderCallback decode) async {
    if (this.current?.call() == false) throw StateError("Picture closed");
    final buffer = await ui.ImmutableBuffer.fromUint8List(data);
    if (this.current?.call() == false) {
      buffer.dispose();
      throw StateError("Picture closed");
    }
    return decode(buffer, getTargetSize: this.targetSize);
  }

  /// The size a picture of `width` by `height` decodes to: never larger.
  ui.TargetImageSize targetSize(int width, int height) {
    final side = this.fill ? min(width, height) : max(width, height);
    // Cropping a panorama to fill a square can otherwise decode almost
    // the entire original. Limit the viewer too, on large displays.
    final pixels = this.thumbnails == null ? 16 << 20 : 1 << 20;
    final limit = sqrt(pixels / (width * height));
    final scale = min(this.px / side, limit);
    if (scale >= 1) return const ui.TargetImageSize();
    int scaled(int n) {
      final size = n * scale;
      return max(1, scale == limit ? size.floor() : size.round());
    }

    return ui.TargetImageSize(width: scaled(width), height: scaled(height));
  }

  /// Kept in its own cache, or in none, as the global cache would keep it
  /// past the account.
  @override
  void resolveStreamForKey(
    ImageConfiguration configuration,
    ImageStream stream,
    AttachedImage key,
    ImageErrorListener handleError,
  ) {
    if (stream.completer != null) return;
    final result =
        this.thumbnails?._thumbnail(key) ??
        this.loadImage(
          key,
          PaintingBinding.instance.instantiateImageCodecWithSize,
        );
    stream.setCompleter(result);
    this.observe?.call(result);
  }

  @override
  bool operator ==(Object other) =>
      other is AttachedImage &&
      other.thumbnails == this.thumbnails &&
      other.id == this.id &&
      other.px == this.px &&
      other.fill == this.fill;

  @override
  int get hashCode => Object.hash(this.thumbnails, this.id, this.px, this.fill);
}

/// The pictures a user's message carries, on the right: one in its own
/// shape, at most [lone] on its longer side, or several in square tiles of
/// [tile], cropped to fill. Each opens the viewer on those not shown as
/// chips, and once it closes, a picture opened by a key has the focus back,
/// at the one shown last.
class MessagePictures extends StatefulWidget {
  const MessagePictures({
    super.key,
    required this.files,
    required this.pictures,
  });

  /// In logical pixels.
  static const double lone = 240;
  static const double tile = 120;

  final List<AttachmentView> files;
  final AttachedPictures pictures;

  @override
  State<MessagePictures> createState() => _MessagePicturesState();
}

class _MessagePicturesState extends State<MessagePictures>
    with AutomaticKeepAliveClientMixin {
  // Keep hearing about failures if the reply scrolls the row off screen.
  @override
  bool wantKeepAlive = false;

  // Keep the exact streams when a pending row becomes a sent row.
  // Their attachment lists cannot identify a replacement row.
  final Map<int, VoidCallback> stop = {};

  void release() {
    for (final stop in this.stop.values) {
      stop();
    }
    this.stop.clear();
    this.failed.dispose();
  }

  /// Each picture's focus, by its place.
  final List<FocusNode> focus = [];

  /// The places of the pictures shown as chips, as they can't be drawn.
  final ValueNotifier<Set<int>> failed = ValueNotifier({});

  @override
  void dispose() {
    if (!this.wantKeepAlive) this.release();
    for (final node in this.focus) {
      node.dispose();
    }
    super.dispose();
  }

  FocusNode focusOf(int place) {
    while (this.focus.length <= place) {
      this.focus.add(FocusNode(debugLabel: "Picture"));
    }
    return this.focus[place];
  }

  Future<void> open(int at) async {
    if (this.wantKeepAlive ||
        this.failed.value.contains(at) ||
        this.widget.pictures.closed.value) {
      return;
    }
    this.wantKeepAlive = true;
    this.updateKeepAlive();
    final keyed = this.focusOf(at).hasFocus;
    final fallback = Focus.maybeOf(this.context, createDependency: false);
    final pictures = this.widget.pictures;
    final last = await openViewer(
      this.context,
      files: this.widget.files,
      at: at,
      failed: this.failed,
      pictures: this.widget.pictures,
    );
    if (keyed && !pictures.closed.value) {
      if (this.mounted && !this.failed.value.contains(last)) {
        this.focusOf(last).requestFocus();
      } else if (fallback?.context?.mounted == true) {
        fallback!.requestFocus();
      }
    }
    this.wantKeepAlive = false;
    if (this.mounted) {
      this.updateKeepAlive();
    } else {
      this.release();
    }
  }

  void observe(int place, ImageStreamCompleter stream) {
    if (!this.mounted) return;
    // First subscribe, then release the previous stream, which can be the
    // same one after a rebuild.
    late final VoidCallback stop;
    void report(bool failed) {
      // Cache hits can call back during build.
      scheduleMicrotask(() {
        if (this.stop[place] == stop) this.report(place, failed);
      });
    }

    final listener = ImageStreamListener((info, _) {
      info.dispose();
      report(false);
    }, onError: (_, _) => report(true));
    stop = () => stream.removeListener(listener);
    stream.addListener(listener);
    this.stop[place]?.call();
    this.stop[place] = stop;
  }

  void report(int place, bool failed) {
    if (this.failed.value.contains(place) == failed) return;
    final excluded = {...this.failed.value};
    if (failed) {
      excluded.add(place);
    } else {
      excluded.remove(place);
    }
    this.failed.value = excluded;
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final files = this.widget.files;
    const tile = MessagePictures.tile;
    return Align(
      alignment: Alignment.centerRight,
      child: ConstrainedBox(
        // Three tiles to a row, at most.
        constraints: const BoxConstraints(maxWidth: 3 * tile + 2 * Space.s200),
        child: Wrap(
          alignment: WrapAlignment.end,
          spacing: Space.s200,
          runSpacing: Space.s200,
          children: [
            for (final (place, file) in files.indexed)
              _Thumbnail(
                file: file,
                lone: files.length == 1,
                pictures: this.widget.pictures,
                focusNode: this.focusOf(place),
                onOpen: () => unawaited(this.open(place)),
                observe: (stream) => this.observe(place, stream),
              ),
          ],
        ),
      ),
    );
  }
}

/// A picture of a message, a button named for it: a plain tile while it
/// loads, then the picture, or its file's chip if its bytes can't be had or
/// drawn. Reports only a frame or an error, never a loading tile.
class _Thumbnail extends StatelessWidget {
  const _Thumbnail({
    required this.file,
    required this.lone,
    required this.pictures,
    required this.focusNode,
    required this.onOpen,
    required this.observe,
  });

  final AttachmentView file;

  /// Its message's only picture, in its own shape.
  final bool lone;
  final AttachedPictures pictures;
  final FocusNode focusNode;
  final VoidCallback onOpen;
  final ValueChanged<ImageStreamCompleter> observe;

  @override
  Widget build(BuildContext context) {
    final side = this.lone ? MessagePictures.lone : MessagePictures.tile;
    final name = this.file.name ?? this.file.mediaType;
    final image = AttachedImage(
      id: this.file,
      px: (side * MediaQuery.devicePixelRatioOf(context)).ceil(),
      fill: !this.lone,
      bytes: this.pictures.reader(this.file),
      observe: this.observe,
      thumbnails: this.pictures.thumbnails,
    );

    Widget button(Widget picture) => Semantics(
      container: true,
      button: true,
      label: "Picture $name",
      onTap: this.onOpen,
      excludeSemantics: true,
      child: ClipRRect(
        borderRadius: BorderRadius.circular(LxRadius.r300),
        child: Stack(
          children: [
            picture,
            Positioned.fill(
              child: Material(
                type: MaterialType.transparency,
                child: InkWell(focusNode: this.focusNode, onTap: this.onOpen),
              ),
            ),
          ],
        ),
      ),
    );

    return Image(
      key: ValueKey(image),
      image: image,
      width: this.lone ? null : side,
      height: this.lone ? null : side,
      fit: this.lone ? BoxFit.contain : BoxFit.cover,
      excludeFromSemantics: true,
      frameBuilder: (context, child, frame, _) {
        return button(
          frame == null
              ? ColoredBox(
                  color: LxPalette.of(context).sunken,
                  child: SizedBox.square(dimension: side),
                )
              : ConstrainedBox(
                  constraints: BoxConstraints(maxWidth: side, maxHeight: side),
                  child: child,
                ),
        );
      },
      errorBuilder: (context, _, _) {
        return SentFileChip(file: this.file);
      },
    );
  }
}
