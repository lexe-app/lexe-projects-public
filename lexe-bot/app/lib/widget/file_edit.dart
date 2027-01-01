// An open file's text as the Files page shows it, to read and to edit in
// place, and the questions that an edit asks.

import 'dart:math' show max;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show Newer;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart'
    show RenderEditable, RenderObject, RenderProxyBox;
import 'package:flutter/services.dart'
    show
        HardwareKeyboard,
        KeyDownEvent,
        KeyEvent,
        LogicalKeyboardKey,
        SmartDashesType,
        SmartQuotesType,
        TextInputFormatter,
        TextInputType;
import 'package:lexe_bot/file_edit.dart'
    show ChangedAnswer, FileEdit, plainEnds;
import 'package:lexe_bot/style.dart' show Fonts, LxPalette, LxRadius, Space;
import 'package:lexe_bot/widget/components.dart'
    show
        AppAlertDialog,
        DialogWords,
        SelfAnswering,
        confirmForGood,
        forGoodFilled;

/// The style of a file's text, shown as it is, in monospace.
TextStyle fileTextStyle(BuildContext context) =>
    DefaultTextStyle.of(context).style.merge(
      Fonts.fontMono.copyWith(
        color: LxPalette.of(context).foreground,
        fontSize: Fonts.size200,
        height: 1.55,
      ),
    );

/// The text of the file that `edit` is of, in one box, to read or to edit.
/// Both are the same kind of field, with the same text, style and room, and
/// only other colors, so that nothing moves as an edit begins or ends. The
/// field is made anew at each, so that undo starts there.
class FileText extends StatefulWidget {
  const FileText({super.key, required this.edit, required this.clear});

  final FileEdit edit;

  /// How far above the page's bottom typing keeps the caret, clear of what
  /// shows there.
  final double clear;

  @override
  State<FileText> createState() => FileTextState();
}

class FileTextState extends State<FileText> {
  static const double _cursorWidth = 2;

  /// What a field keeps free at the end of each line, for a caret there. The
  /// box's padding gives it up, so that lines wrap as any text's in the box.
  static const double _caretRoom = _cursorWidth + 1;

  /// The box's value since which the page may not scroll to the caret.
  TextEditingValue? _held;

  FileEdit get edit => this.widget.edit;

  /// Whether the page stays where it is, though the field asks to show its
  /// caret, as it does when it gets the focus or a keyboard comes up: until
  /// the user does something in the field.
  bool get _still {
    if (this._held != this.edit.box.value) this._held = null;
    return this._held != null;
  }

  void _release() => this._held = null;

  /// Keeps the page where it is, whatever gives the field the focus, until
  /// the user does something in it.
  void hold() => this._held = this.edit.box.value;

  /// The page keys scroll the page, and leave the caret where it is. The field
  /// is as tall as its text, so it would take one for the text's end.
  static const Map<SingleActivator, Intent> _pageKeys = {
    SingleActivator(LogicalKeyboardKey.pageUp): ScrollIntent(
      direction: AxisDirection.up,
      type: ScrollIncrementType.page,
    ),
    SingleActivator(LogicalKeyboardKey.pageDown): ScrollIntent(
      direction: AxisDirection.down,
      type: ScrollIncrementType.page,
    ),
  };

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is KeyDownEvent) this._release();
    for (final MapEntry(:key, value: intent) in _pageKeys.entries) {
      if (!key.accepts(event, HardwareKeyboard.instance)) continue;
      Actions.maybeInvoke(this.context, intent);
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  /// Gives the text the focus, with the page left where it is.
  void focus() {
    this.hold();
    this.edit.focus.requestFocus();
  }

  /// Gives the text the focus as an edit begins, the caret at the first line
  /// that shows whole under `under`, down the screen, unless text is
  /// selected.
  void begin(double under) {
    final selection = this.edit.box.selection;
    final text = this.edit.focus.context
        ?.findAncestorStateOfType<EditableTextState>()
        ?.renderEditable;
    if (text != null && (!selection.isValid || selection.isCollapsed)) {
      final at = _firstWhole(text, under);
      this.edit.box.selection = TextSelection.fromPosition(at);
    }
    this.focus();
  }

  /// The start of the first line of `text` that shows whole under `under`.
  static TextPosition _firstWhole(RenderEditable text, double under) {
    final top = max(0.0, text.globalToLocal(Offset(0, under)).dy);
    TextPosition at(double y) =>
        text.getPositionForPoint(text.localToGlobal(Offset(0, y)));

    final line = at(top);
    final middle = text.getLocalRectForCaret(line).center.dy;
    final height = text.preferredLineHeight;
    // Half a pixel, as where lines are laid out is rounded.
    final cut = middle - height / 2 < top - 0.5;
    return cut ? at(middle + height) : line;
  }

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final edit = this.edit;
    final editing = edit.editing;
    final radius = BorderRadius.circular(LxRadius.r300);
    return Container(
      padding: const EdgeInsets.fromLTRB(
        Space.s400,
        Space.s400,
        Space.s400 - _caretRoom,
        Space.s400,
      ),
      decoration: BoxDecoration(
        color: editing ? p.surface : p.sunken,
        borderRadius: radius,
      ),
      // A focused field's border, drawn inside the box, so it takes no room.
      foregroundDecoration: BoxDecoration(
        border: editing ? Border.all(color: p.fgSecondary, width: 1.5) : null,
        borderRadius: radius,
      ),
      child: Semantics(
        container: true,
        label: editing ? "Text of ${edit.name}" : null,
        // The field itself stays editable while a save is under way, to keep
        // its caret and a phone's keyboard.
        readOnly: editing && !edit.takes ? true : null,
        child: Focus(
          canRequestFocus: false,
          skipTraversal: true,
          includeSemantics: false,
          onKeyEvent: this._onKey,
          child: Listener(
            onPointerDown: (_) => this._release(),
            child: _Still(
              still: () => this._still,
              child: TextField(
                // Kept over a new box, a field's undo history would miss the
                // text that the box starts with.
                key: ObjectKey(edit.box),
                controller: edit.box,
                focusNode: edit.focus,
                readOnly: !editing,
                maxLines: null,
                decoration: null,
                keyboardType: TextInputType.multiline,
                style: fileTextStyle(context),
                cursorWidth: _cursorWidth,
                scrollPhysics: const NeverScrollableScrollPhysics(),
                scrollPadding: EdgeInsets.only(bottom: this.widget.clear),
                autocorrect: false,
                enableSuggestions: false,
                smartDashesType: SmartDashesType.disabled,
                smartQuotesType: SmartQuotesType.disabled,
                spellCheckConfiguration:
                    const SpellCheckConfiguration.disabled(),
                inputFormatters: [
                  TextInputFormatter.withFunction(
                    (was, now) => edit.takes ? plainEnds(was, now) : was,
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Keeps what asks to be shown in `child` from scrolling the page while
/// `still` holds.
class _Still extends SingleChildRenderObjectWidget {
  const _Still({required this.still, required super.child});

  final ValueGetter<bool> still;

  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderStill(this.still);

  @override
  void updateRenderObject(BuildContext context, _RenderStill renderObject) =>
      renderObject.still = this.still;
}

class _RenderStill extends RenderProxyBox {
  _RenderStill(this.still);

  ValueGetter<bool> still;

  @override
  void showOnScreen({
    RenderObject? descendant,
    Rect? rect,
    Duration duration = Duration.zero,
    Curve curve = Curves.ease,
  }) {
    if (this.still()) return;
    super.showOnScreen(
      descendant: descendant,
      rect: rect,
      duration: duration,
      curve: curve,
    );
  }
}

/// Asks whether `edit`'s changes, which aren't saved, may go.
Future<bool> askDiscard(BuildContext context, FileEdit edit) => confirmForGood(
  context,
  title: "Discard changes?",
  body: "Your changes to ${edit.name} aren't saved.",
  cancel: "Keep editing",
  action: "Discard",
);

/// Asks whether the page may go while `edit`'s save is under way. If the save
/// ends first, the page goes if the text is saved, and else stays.
Future<bool> askLeaveSaving(BuildContext context, FileEdit edit) =>
    confirmForGood(
      context,
      title: "${edit.name} is still saving",
      body: "If you leave now and the save fails, your changes are lost.",
      cancel: "Stay",
      action: "Leave",
      settles: (
        on: edit,
        answer: () => edit.saving ? null : (value: !edit.unsaved),
      ),
    );

/// Asks what to do about `edit`'s file, which a save found `newer`. Closed
/// without an answer, it gives none, as it closes if the edit ends.
Future<ChangedAnswer?> askAboutNewer(
  BuildContext context,
  FileEdit edit,
  Newer newer,
) {
  final p = LxPalette.of(context);
  final name = edit.name;
  final (title, body, replace) = switch (newer) {
    Newer.changed => (
      "$name changed since you opened it",
      "Your changes aren't saved yet. Replace the file with your text, or "
          "discard your changes and show the new version.",
      "Replace file",
    ),
    Newer.gone => (
      "$name no longer exists",
      "Your changes aren't saved yet. Save your text as a new file, or "
          "discard your changes.",
      "Save as new file",
    ),
  };
  return showDialog<ChangedAnswer>(
    context: context,
    builder: (context) {
      void answer(ChangedAnswer answer) => Navigator.of(context).pop(answer);
      return SelfAnswering<ChangedAnswer>(
        settles: (on: edit, answer: () => edit.editing ? null : (value: null)),
        child: AppAlertDialog(
          title: Text(title),
          content: DialogWords(body, color: p.fgSecondary),
          // Where they don't fit side by side, the last is on top.
          actionsOverflowDirection: VerticalDirection.up,
          actionsOverflowButtonSpacing: Space.s200,
          actions: [
            TextButton(
              autofocus: true,
              onPressed: () => answer(ChangedAnswer.keep),
              child: const Text("Keep editing"),
            ),
            OutlinedButton(
              onPressed: () => answer(ChangedAnswer.show),
              style: OutlinedButton.styleFrom(minimumSize: const Size(96, 44)),
              child: const Text("Discard changes"),
            ),
            FilledButton(
              onPressed: () => answer(ChangedAnswer.replace),
              style: newer == Newer.changed
                  ? forGoodFilled(p)
                  : FilledButton.styleFrom(minimumSize: const Size(96, 44)),
              child: Text(replace),
            ),
          ],
        ),
      );
    },
  );
}
