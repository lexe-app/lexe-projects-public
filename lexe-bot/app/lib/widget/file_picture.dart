// A picture on a home's computer, shown on the Files page.

import 'dart:async' show unawaited;
import 'dart:typed_data' show BytesBuilder, Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart' show FailedCallException;
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart' show SvgPicture;
import 'package:lexe_bot/files.dart' show baseName;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxPalette, LxRadius, Space;
import 'package:lexe_bot/transfers.dart'
    show FileCalls, FileChanged, FileTooLarge, readByRanges;
import 'package:lexe_bot/widget/blocks.dart' show formatBytes;
import 'package:lexe_bot/widget/components.dart' show ErrorLine, Spinner;

/// The largest picture shown, as on the web; a larger one is downloaded.
const int maxShown = 32 * 1024 * 1024;

/// The picture at `path` on `home`, of `size` bytes as listed: shown from
/// `data` if its home gave it already, else read by ranges, with its
/// progress meanwhile; or why it can't show.
class FilePicture extends StatefulWidget {
  const FilePicture({
    super.key,
    required this.calls,
    required this.home,
    required this.path,
    required this.size,
    this.data,
  });

  final FileCalls calls;
  final String home;
  final String path;
  final int size;
  final Uint8List? data;

  @override
  State<FilePicture> createState() => _FilePictureState();
}

class _FilePictureState extends State<FilePicture> {
  /// The bytes read so far, of the file's size as its home last said.
  late int done;
  late int size;
  Uint8List? data;
  String? why;

  @override
  void initState() {
    super.initState();
    this.start();
  }

  /// Reads the picture from its start, unless it's given or too large to
  /// show.
  void start() {
    this.done = 0;
    this.size = this.widget.size;
    this.data = this.widget.data;
    this.why = null;
    if (this.data == null && this.size <= maxShown) unawaited(this.read());
  }

  Future<void> read() async {
    final changed =
        "${baseName(this.widget.path)} changed while it was opening. "
        "Try again.";
    final read = BytesBuilder(copy: false);
    String? why;
    try {
      final whole = await readByRanges(
        this.widget.calls,
        this.widget.home,
        this.widget.path,
        write: (data) async => read.add(data),
        limit: maxShown,
        progress: (done, size) {
          if (!this.mounted) return;
          this.setState(() {
            this.done = done;
            this.size = size;
          });
        },
        stopped: () => !this.mounted,
      );
      if (!whole) return;
    } on FileChanged {
      why = changed;
    } on FileTooLarge {
      // It grew past the limit since it was listed.
      why = changed;
    } on FailedCallException catch (e) {
      why = e.error.message;
    }
    if (!this.mounted) return;
    this.setState(() {
      this.why = why;
      if (why == null) this.data = read.takeBytes();
    });
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final note = context.fonts.fontUI.copyWith(
      color: p.fgSecondary,
      height: 1.4,
      fontFeatures: [Fonts.featTabularNumbers],
    );
    final name = baseName(this.widget.path);

    if (this.size > maxShown) {
      return Text(
        "This file is ${formatBytes(this.size)}, too large to show here. "
        "Download the file, then open the downloaded copy.",
        style: note,
      );
    }
    if (this.why case final why?) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          ErrorLine(why),
          TextButton(
            onPressed: () => this.setState(this.start),
            child: const Text("Try again"),
          ),
        ],
      );
    }
    final data = this.data;
    if (data == null) {
      return Row(
        children: [
          const Spinner(size: 16),
          const SizedBox(width: Space.s200),
          Flexible(
            child: Text(
              "Loading ${formatBytes(this.done)} of ${formatBytes(this.size)}",
              style: note,
            ),
          ),
        ],
      );
    }
    Widget cantShow(BuildContext _, Object _, StackTrace? _) => ErrorLine(
      "$name can't be shown here. Download the file, then open the "
      "downloaded copy.",
    );
    return Align(
      alignment: Alignment.centerLeft,
      child: ClipRRect(
        borderRadius: BorderRadius.circular(LxRadius.r300),
        // flutter_svg fetches nothing an SVG names, and runs none of its
        // scripts.
        child: name.toLowerCase().endsWith(".svg")
            ? SvgPicture.memory(
                data,
                semanticsLabel: name,
                errorBuilder: cantShow,
              )
            : Image.memory(
                data,
                semanticLabel: name,
                filterQuality: FilterQuality.medium,
                errorBuilder: cantShow,
              ),
      ),
    );
  }
}
