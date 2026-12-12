// The core's cap on a message's length, which the fields that write a
// message check.

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// The longest message the core sends, in UTF-16 code units, which a
/// [String]'s length counts: a copy of the client's
/// `AccountState::MAX_MESSAGE_UNITS`.
const maxMessage = 100000;

/// Keeps out of a field an insertion of more than a character that would
/// take its text past [maxMessage], as a paste by the keyboard, the menu or
/// the toolbar does, and hands it to `onPaste`: so that the field never lays
/// such a text out. A character typed past it goes in, as does an input
/// method's.
class OverCapPaste extends TextInputFormatter {
  OverCapPaste(this.onPaste);

  final void Function(String text) onPaste;

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue old,
    TextEditingValue value,
  ) {
    final composing = old.composing.isValid || value.composing.isValid;
    if (value.text.length <= maxMessage || composing) return value;
    final at = old.selection.isValid
        ? old.selection
        : TextSelection.collapsed(offset: old.text.length);
    final inserted = value.text.length - old.text.length + at.end - at.start;
    if (inserted <= 0) return value;
    final text = value.text.substring(at.start, at.start + inserted);
    // A character typed, or not an insertion over the selection.
    if (text.characters.skip(1).isEmpty ||
        old.text.replaceRange(at.start, at.end, text) != value.text) {
      return value;
    }
    this.onPaste(text);
    return old;
  }
}
