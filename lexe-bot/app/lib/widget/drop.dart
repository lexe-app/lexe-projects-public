// Files dropped on a desktop's window.

import 'dart:io' show FileSystemEntity;

import 'package:desktop_drop/desktop_drop.dart'
    show DropDoneDetails, DropItemDirectory, DropTarget;
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart';
import 'package:lexe_bot/widget/components.dart' show isDesktop;

/// What the user dropped: its files, and the names of its folders.
typedef Dropped = ({List<XFile> files, List<String> folders});

/// Takes files dropped on `child` on a desktop, while `enabled` and its page
/// is in front, for `onDrop`. `builder` shows `child`, told whether files are
/// dragged over it, and must keep `child` in the same place either way.
class FileDrop extends StatefulWidget {
  const FileDrop({
    super.key,
    this.enabled = true,
    required this.onDrop,
    required this.builder,
    required this.child,
  });

  final bool enabled;
  final ValueChanged<Dropped> onDrop;
  final Widget Function(BuildContext context, bool dragging, Widget child)
  builder;
  final Widget child;

  @override
  State<FileDrop> createState() => _FileDropState();
}

class _FileDropState extends State<FileDrop> {
  // A target disabled mid-drag ends the drag within this widget's build,
  // where setState can't run, so the builder listens to this instead.
  final ValueNotifier<bool> dragging = ValueNotifier(false);

  @override
  void dispose() {
    this.dragging.dispose();
    super.dispose();
  }

  /// Hands `onDrop` the drop at once, before its page can move on, say to
  /// another folder.
  void drop(DropDoneDetails details) {
    final files = <XFile>[];
    final folders = <String>[];
    for (final item in details.files) {
      // Only macOS says which is a folder.
      if (item is DropItemDirectory ||
          FileSystemEntity.isDirectorySync(item.path)) {
        folders.add(item.name);
      } else {
        files.add(item);
      }
    }
    this.widget.onDrop((files: files, folders: folders));
  }

  @override
  Widget build(BuildContext context) => DropTarget(
    // Every target in the window hears a drop within it, so one under a
    // dialog or another page takes none.
    enable:
        isDesktop &&
        this.widget.enabled &&
        (ModalRoute.isCurrentOf(context) ?? true),
    onDragEntered: (_) => this.dragging.value = true,
    onDragExited: (_) => this.dragging.value = false,
    onDragDone: this.drop,
    child: ValueListenableBuilder(
      valueListenable: this.dragging,
      builder: (context, dragging, child) =>
          this.widget.builder(context, dragging, child!),
      child: this.widget.child,
    ),
  );
}

/// A dashed outline, 2 wide, inside its box: where files dragged over it
/// would drop.
class DashedOutline extends CustomPainter {
  const DashedOutline({required this.color, required this.radius});

  final Color color;
  final double radius;

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = this.color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2;
    final box = RRect.fromRectAndRadius(
      (Offset.zero & size).deflate(1),
      Radius.circular(this.radius),
    );
    for (final line in (Path()..addRRect(box)).computeMetrics()) {
      // Dashes of 6, 4 apart.
      for (var at = 0.0; at < line.length; at += 10) {
        canvas.drawPath(line.extractPath(at, at + 6), paint);
      }
    }
  }

  @override
  bool shouldRepaint(DashedOutline old) =>
      old.color != this.color || old.radius != this.radius;
}
