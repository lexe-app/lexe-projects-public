// Math drawn natively from a formula's TeX by flutter_math_fork, by the web's
// rules (`web/src/chat/math.ts`). The package draws no link, image or HTML.
// The colour commands are macros that drop the colour, and lengths have no
// bound. So a formula is still checked: one that sets a colour or a length
// of [maxEm] or more is left as its source, as is one that is longer than
// [maxTex], defines a macro, or doesn't parse.

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_math_fork/ast.dart';
import 'package:flutter_math_fork/flutter_math.dart';
import 'package:flutter_math_fork/tex.dart';
import 'package:lexe_bot/style.dart' show Fonts;

/// The longest TeX drawn, in UTF-16 code units.
const maxTex = 4000;

/// The length, either way and in ems, that a formula's must stay under.
const maxEm = 100.0;

/// The most parsed formulas kept, for formulas drawn again as a reply streams.
const _kept = 500;

/// TeX's fonts look small beside the app's at the same size, so math is
/// drawn this much larger, as KaTeX draws it on the web.
const _scale = 1.21;

/// The colour commands, as macros that draw what they colour without it, as
/// on the web, whose `math.ts` says how.
final _uncoloured = {
  r"\color": MacroDefinition.fromString(r"\@secondoftwo{#1}{}"),
  r"\textcolor": MacroDefinition.fromString(r"\@secondoftwo{#1}{{#2}}"),
  r"\colorbox": MacroDefinition.fromString(r"\@secondoftwo{#1}{\text{#2}}"),
  r"\fcolorbox": MacroDefinition.fromString(r"\@secondoftwo{#1#2}{\text{#3}}"),
};

/// The commands that define a macro. A formula that names one, or one of the
/// parser's own commands, whose names have an `@`, is refused, as on the web,
/// whose `math.ts` says why.
const _definers = {
  "def",
  "gdef",
  "edef",
  "xdef",
  "let",
  "futurelet",
  "newcommand",
  "renewcommand",
  "providecommand",
};

/// Each command as the parser reads it: a backslash, then letters and `@`s,
/// or any one character.
final _command = RegExp(r"\\([a-zA-Z@]+|.)", dotAll: true);

/// Each formula's tree, by whether it is display math and its TeX, or null
/// if left as its source.
final Map<(bool, String), SyntaxTree?> _trees = {};

/// Formula `tex` drawn in `style`'s size and colour, read out as its TeX and
/// selected whole, as [mathText]; or null if it is left as its source.
Widget? drawnMath(
  String tex, {
  required bool display,
  required TextStyle style,
}) {
  final tree = _tree(tex, display);
  if (tree == null) return null;
  return Semantics(
    container: true,
    label: tex,
    child: ExcludeSemantics(
      child: _WholeSelection(
        copied: mathText(tex, display: display),
        child: Math(
          ast: tree,
          mathStyle: display ? MathStyle.display : MathStyle.text,
          textStyle: style.copyWith(
            fontSize: (style.fontSize ?? Fonts.size250) * _scale,
          ),
          // Parsed, but not drawn.
          onErrorFallback: (_) => Text(tex, style: style),
        ),
      ),
    ),
  );
}

/// A formula as markdown: between `$`, or `$$` for display math. A `$` beside
/// a space neither opens nor closes math, so the TeX is trimmed.
String mathText(String tex, {required bool display}) {
  final mark = display ? r"$$" : r"$";
  return "$mark${tex.trim()}$mark";
}

SyntaxTree? _tree(String tex, bool display) {
  final key = (display, tex);
  final SyntaxTree? tree;
  if (_trees.containsKey(key)) {
    tree = _trees.remove(key);
  } else {
    tree = _parse(tex, display);
    if (_trees.length >= _kept) _trees.remove(_trees.keys.first);
  }
  // Kept in the order last drawn, the oldest first.
  _trees[key] = tree;
  return tree;
}

/// Formula `tex`, parsed, or null if it is left as its source.
SyntaxTree? _parse(String tex, bool display) {
  if (tex.length > maxTex || _definesMacro(tex)) return null;
  final EquationRowNode root;
  try {
    final settings = TexParserSettings(
      displayMode: display,
      // Ordinary formulas break LaTeX's other rules, as `≤` and display
      // math's `\\` do, and are drawn as meant; a `%` without a line after
      // it would hide the rest of its formula.
      strictFun: (code, _, _) =>
          code == "commentAtEnd" ? Strict.error : Strict.ignore,
      macros: _uncoloured,
    );
    root = TexParser(tex, settings).parse();
  } on Object {
    return null;
  }
  if (!_allowed(root)) return null;
  return SyntaxTree(greenRoot: root);
}

/// Whether `tex` names a command of [_definers], or one of the parser's own.
bool _definesMacro(String tex) => _command.allMatches(tex).any((command) {
  final name = command[1]!;
  return _definers.contains(name) || name.contains("@");
});

/// Whether `node` and its children set no colour and no length of [maxEm]
/// or more.
bool _allowed(GreenNode node) {
  final refused = switch (node) {
    StyleNode(:final optionsDiff) => optionsDiff.color != null,
    EnclosureNode(:final bordercolor, :final backgroundcolor) =>
      bordercolor != null || backgroundcolor != null,
    SpaceNode(:final height, :final width, :final depth, :final shift) => [
      height,
      width,
      depth,
      shift,
    ].any(_tooFar),
    RaiseBoxNode(:final dy) => _tooFar(dy),
    FracNode(:final barSize) => barSize != null && _tooFar(barSize),
    _ => false,
  };
  return !refused &&
      node.children.every((child) => child == null || _allowed(child));
}

bool _tooFar(Measurement length) {
  final options = MathOptions.textOptions;
  return length.toLpUnder(options).abs() >= maxEm * options.fontSize;
}

/// `child`, which a selection takes whole, as `copied`, or not at all. After
/// Flutter's `selectable_region.0.dart` example.
class _WholeSelection extends StatelessWidget {
  const _WholeSelection({required this.copied, required this.child});

  final String copied;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final registrar = SelectionContainer.maybeOf(context);
    if (registrar == null) return this.child;
    return _Selectable(
      registrar: registrar,
      copied: this.copied,
      color: DefaultSelectionStyle.of(context).selectionColor,
      child: this.child,
    );
  }
}

class _Selectable extends SingleChildRenderObjectWidget {
  const _Selectable({
    required this.registrar,
    required this.copied,
    required this.color,
    required super.child,
  });

  final SelectionRegistrar registrar;
  final String copied;
  final Color? color;

  @override
  _RenderSelectable createRenderObject(BuildContext context) =>
      _RenderSelectable(this.registrar, this.copied, this.color);

  @override
  void updateRenderObject(BuildContext context, _RenderSelectable render) =>
      render
        ..registrar = this.registrar
        ..copied = this.copied
        ..color = this.color;
}

class _RenderSelectable extends RenderProxyBox
    with Selectable, SelectionRegistrant {
  _RenderSelectable(SelectionRegistrar registrar, this.copied, this._color) {
    this.registrar = registrar;
    this._geometry.addListener(this.markNeedsPaint);
  }

  String copied;

  Color? get color => this._color;
  Color? _color;
  set color(Color? color) {
    if (color == this._color) return;
    this._color = color;
    this.markNeedsPaint();
  }

  static const _none = SelectionGeometry(
    status: SelectionStatus.none,
    hasContent: true,
  );
  final _geometry = ValueNotifier<SelectionGeometry>(_none);

  /// The selection's edges, in local coordinates, if it has both.
  Offset? _start;
  Offset? _end;

  LayerLink? _startHandle;
  LayerLink? _endHandle;

  @override
  void addListener(VoidCallback listener) =>
      this._geometry.addListener(listener);

  @override
  void removeListener(VoidCallback listener) =>
      this._geometry.removeListener(listener);

  @override
  SelectionGeometry get value => this._geometry.value;

  @override
  List<Rect> get boundingBoxes => [this.paintBounds];

  @override
  int get contentLength => 1;

  @override
  SelectedContent? getSelectedContent() =>
      this.value.hasSelection ? SelectedContent(plainText: this.copied) : null;

  @override
  SelectedContentRange? getSelection() => this.value.hasSelection
      ? const SelectedContentRange(startOffset: 0, endOffset: 1)
      : null;

  /// Selected whole if the selection's edges span any of it.
  void _updateGeometry() {
    final (start, end) = (this._start, this._end);
    final box = Offset.zero & this.size;
    if (start == null ||
        end == null ||
        box.intersect(Rect.fromPoints(start, end)).isEmpty) {
      this._geometry.value = _none;
      return;
    }
    final left = SelectionPoint(
      localPosition: box.bottomLeft,
      lineHeight: box.height,
      handleType: TextSelectionHandleType.left,
    );
    final right = SelectionPoint(
      localPosition: box.bottomRight,
      lineHeight: box.height,
      handleType: TextSelectionHandleType.right,
    );
    final reversed = start.dy != end.dy ? start.dy > end.dy : start.dx > end.dx;
    this._geometry.value = SelectionGeometry(
      status: SelectionStatus.uncollapsed,
      hasContent: true,
      startSelectionPoint: reversed ? right : left,
      endSelectionPoint: reversed ? left : right,
      selectionRects: [box],
    );
  }

  @override
  SelectionResult dispatchSelectionEvent(SelectionEvent event) {
    var result = SelectionResult.none;
    switch (event) {
      case SelectionEdgeUpdateEvent(:final type, :final globalPosition):
        final box = Offset.zero & this.size;
        final point = this.globalToLocal(globalPosition);
        final adjusted = SelectionUtils.adjustDragOffset(box, point);
        if (type == SelectionEventType.startEdgeUpdate) {
          this._start = adjusted;
        } else {
          this._end = adjusted;
        }
        // A scrollable sends an edge past it as `Offset.infinite`, which is
        // NaN here. So, as in `RenderParagraph`, the edge is before the box
        // or after it by where it was moved to.
        result = box.contains(point)
            ? SelectionResult.end
            : adjusted == box.topLeft
            ? SelectionResult.previous
            : SelectionResult.next;
      case ClearSelectionEvent():
        this._start = this._end = null;
      case SelectAllSelectionEvent() ||
          SelectWordSelectionEvent() ||
          SelectParagraphSelectionEvent():
        this._start = Offset.zero;
        this._end = Offset.infinite;
      case GranularlyExtendSelectionEvent(:final forward, :final isEnd):
        result = this._extend(forward, isEnd, forward);
      case DirectionallyExtendSelectionEvent(
        :final direction,
        :final dx,
        :final isEnd,
      ):
        final x = this.globalToLocal(Offset(dx, 0)).dx;
        final forward = switch (direction) {
          SelectionExtendDirection.backward ||
          SelectionExtendDirection.previousLine => false,
          SelectionExtendDirection.forward ||
          SelectionExtendDirection.nextLine => true,
        };
        final toEnd = switch (direction) {
          SelectionExtendDirection.previousLine => false,
          SelectionExtendDirection.nextLine => true,
          SelectionExtendDirection.backward => x >= 0,
          SelectionExtendDirection.forward => x > this.size.width,
        };
        result = this._extend(forward, isEnd, toEnd);
      default:
        break;
    }
    this._updateGeometry();
    return result;
  }

  /// Moves the selection's end, if `isEnd`, else its start, to this box's
  /// end if `toEnd`, else to its start, in a selection made `forward` or
  /// back.
  SelectionResult _extend(bool forward, bool isEnd, bool toEnd) {
    // A selection begins at the side it moves away from.
    if (this._start == null || this._end == null) {
      this._start = this._end = forward ? Offset.zero : Offset.infinite;
    }
    final moved = toEnd ? Offset.infinite : Offset.zero;
    final unmoved = isEnd ? moved == this._end : moved == this._start;
    if (isEnd) {
      this._end = moved;
    } else {
      this._start = moved;
    }
    if (!unmoved) return SelectionResult.end;
    return forward ? SelectionResult.next : SelectionResult.previous;
  }

  @override
  void pushHandleLayers(LayerLink? startHandle, LayerLink? endHandle) {
    if (startHandle == this._startHandle && endHandle == this._endHandle) {
      return;
    }
    this._startHandle = startHandle;
    this._endHandle = endHandle;
    this.markNeedsPaint();
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    super.paint(context, offset);
    final value = this.value;
    if (!value.hasSelection) return;
    final color = this._color;
    if (color != null) {
      final box = offset & this.size;
      context.canvas.drawRect(box, Paint()..color = color);
    }
    for (final (link, point) in [
      (this._startHandle, value.startSelectionPoint),
      (this._endHandle, value.endSelectionPoint),
    ]) {
      if (link == null || point == null) continue;
      context.pushLayer(
        LeaderLayer(link: link, offset: offset + point.localPosition),
        (context, offset) {},
        Offset.zero,
      );
    }
  }

  @override
  void dispose() {
    this._geometry.dispose();
    this._startHandle = this._endHandle = null;
    super.dispose();
  }
}
