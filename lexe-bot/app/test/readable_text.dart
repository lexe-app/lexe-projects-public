import 'dart:math' show max, min;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart'
    show MatrixUtils, RenderObject, RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxPalette;

/// WCAG AA minimum contrast ratio for normal-sized text.
const minimumTextContrast = 4.5;

/// Contrast ratio of two colors, computed from their relative luminance.
double textContrast(Color foreground, Color background) {
  final fg = foreground.computeLuminance();
  final bg = background.computeLuminance();
  return (max(fg, bg) + 0.05) / (min(fg, bg) + 0.05);
}

/// Check the painted text runs, including inherited styles and inline spans.
void expectReadableText(WidgetTester tester) {
  final failures = <String>{};
  var checked = 0;
  for (final element in tester.elementList(find.byType(RichText))) {
    // Every Text builds a RichText. Inspect the resolved span once here.
    final paragraph = element.renderObject! as RenderParagraph;
    final view = View.of(element);
    final viewport = Offset.zero & (view.physicalSize / view.devicePixelRatio);
    if (!paragraph.hasSize || !_isVisible(paragraph, viewport)) continue;

    final layers = _textLayers(element, paragraph);
    if (layers == null) continue;
    final page = LxPalette.of(element).background;
    void check(TextSpan span, Color color, Color background) {
      final foreground =
          span.style?.foreground?.color ?? span.style?.color ?? color;
      final fill = span.style?.background?.color ?? span.style?.backgroundColor;
      final behind = fill == null
          ? background
          : Color.alphaBlend(fill, background);
      final words = span.text?.trim();
      // These glyphs are drawn as text but serve as dividers or bullets.
      if (words != null &&
          words.isNotEmpty &&
          !const {'›', '○', '●', '•'}.contains(words)) {
        checked += 1;
        var bg = behind;
        var fg = Color.alphaBlend(foreground, bg);
        for (final (fill, opacity) in layers) {
          if (fill != null) {
            bg = Color.alphaBlend(bg, fill);
            fg = Color.alphaBlend(fg, fill);
          }
          if (opacity != 1) {
            bg = bg.withValues(alpha: bg.a * opacity);
            fg = fg.withValues(alpha: fg.a * opacity);
          }
        }
        bg = Color.alphaBlend(bg, page);
        fg = Color.alphaBlend(fg, page);
        final ratio = textContrast(fg, bg);
        if (ratio < minimumTextContrast) {
          failures.add(
            '${ratio.toStringAsFixed(2)}:1 for "$words" ($fg on $bg)',
          );
        }
      }
      for (final child in span.children ?? const <InlineSpan>[]) {
        if (child is TextSpan) check(child, foreground, behind);
      }
    }

    if (paragraph.text case final TextSpan span) {
      check(span, Colors.black, Colors.transparent);
    }
  }
  expect(checked, greaterThan(0), reason: 'No visible text was checked');
  expect(failures, isEmpty, reason: failures.join('\n'));
}

bool _isVisible(RenderParagraph paragraph, Rect viewport) {
  var bounds = MatrixUtils.transformRect(
    paragraph.getTransformTo(null),
    paragraph.paintBounds,
  ).intersect(viewport);
  RenderObject child = paragraph;
  for (var parent = child.parent; parent != null; parent = child.parent) {
    final clip = parent.describeApproximatePaintClip(child);
    if (clip != null) {
      bounds = bounds.intersect(
        MatrixUtils.transformRect(parent.getTransformTo(null), clip),
      );
    }
    if (bounds.isEmpty) return false;
    child = parent;
  }
  return !bounds.isEmpty;
}

List<(Color?, double)>? _textLayers(
  Element element,
  RenderParagraph paragraph,
) {
  final layers = <(Color?, double)>[];
  final decoration = element.findAncestorWidgetOfExactType<InputDecorator>();
  final input = decoration?.decoration;
  final inputBox = InputDecorator.containerOf(element);
  final inputBounds = inputBox == null
      ? null
      : MatrixUtils.transformRect(
          inputBox.getTransformTo(null),
          inputBox.paintBounds,
        );
  final inField =
      inputBounds?.contains(
        paragraph.localToGlobal(paragraph.paintBounds.center),
      ) ??
      false;
  var visible = true;
  element.visitAncestorElements((ancestor) {
    final widget = ancestor.widget;
    final disabled = switch (widget) {
      ButtonStyleButton(:final enabled) || ListTile(:final enabled) => !enabled,
      TextField(enabled: false) || MenuItemButton(onPressed: null) => true,
      Semantics(:final properties) => properties.enabled == false,
      _ => false,
    };
    final opacity = switch (widget) {
      Opacity(:final opacity) => opacity,
      FadeTransition(:final opacity) => opacity.value,
      _ => 1.0,
    };
    if (disabled || widget is Icon || opacity == 0) {
      visible = false;
      return false;
    }
    final fill = switch (widget) {
      ColoredBox(:final color) ||
      PhysicalModel(:final color) ||
      PhysicalShape(:final color) => color,
      DecoratedBox(
        position: DecorationPosition.background,
        :final decoration,
      ) =>
        _fillOf(decoration),
      Ink(:final decoration) => _fillOf(decoration),
      InputDecorator()
          when identical(widget, decoration) &&
              inField &&
              input?.filled == true =>
        input?.fillColor,
      _ => null,
    };
    if (fill != null || opacity != 1) layers.add((fill, opacity));
    return true;
  });
  return visible ? layers : null;
}

Color? _fillOf(Decoration? decoration) => switch (decoration) {
  BoxDecoration(:final color) || ShapeDecoration(:final color) => color,
  _ => null,
};
