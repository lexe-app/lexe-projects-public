// A QR code, as the core encodes it, dark on white in both themes.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';

/// `data` as a QR code, `size` a side, or nothing if it is too long for one.
class QrCode extends StatelessWidget {
  const QrCode({super.key, required this.data, this.size = 220});

  final String data;
  final double size;

  /// The quiet zone around the code, in modules.
  static const margin = 4;

  @override
  Widget build(BuildContext context) {
    final code = rs.qrCode(data: this.data);
    if (code == null) return const SizedBox.shrink();
    return Semantics(
      label: "QR code",
      image: true,
      child: ClipRRect(
        borderRadius: BorderRadius.circular(8),
        child: CustomPaint(
          size: Size.square(this.size),
          painter: _QrPainter(code),
        ),
      ),
    );
  }
}

class _QrPainter extends CustomPainter {
  _QrPainter(this.code);

  final rs.QrCode code;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(Offset.zero & size, Paint()..color = Colors.white);

    // Each dark module, a square of `unit` inside the margin.
    final side = this.code.size;
    final unit = size.width / (side + 2 * QrCode.margin);
    final dark = Path();
    for (var i = 0; i < this.code.dark.length; i++) {
      if (!this.code.dark[i]) continue;
      final (row, column) = (i ~/ side, i % side);
      dark.addRect(
        Rect.fromLTWH(
          (column + QrCode.margin) * unit,
          (row + QrCode.margin) * unit,
          unit,
          unit,
        ),
      );
    }
    canvas.drawPath(
      dark,
      Paint()
        ..color = Colors.black
        ..isAntiAlias = false,
    );
  }

  @override
  bool shouldRepaint(_QrPainter old) => old.code != this.code;
}
