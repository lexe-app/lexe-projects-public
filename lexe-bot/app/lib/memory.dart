// The words of what a home's agent remembers: its block in Settings, and the
// tools that change it.

import 'dart:convert' show utf8;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ChangeAuthor, ChangeView, HomeKind, HomeView;
import 'package:intl/intl.dart' show NumberFormat;
import 'package:lexe_bot/date_format.dart' as date_format;

/// The line under the block's heading, in `home`'s words for itself.
String memoryIntro(HomeView home) {
  final where = home.kind == HomeKind.cloud ? "computer" : "machine";
  return "Your agent keeps this from one chat to the next. Every new chat on "
      "this $where starts with it.";
}

/// How much of a memory of at most `max` bytes `text` takes, from 80% of it
/// on: "7,412 of 8,000", or past it "8,123 of 8,000, 123 over"; else null.
/// Bytes in UTF-8, as the core measures a memory.
({String line, bool over})? memoryCount(String text, int max) =>
    count(utf8.encode(text).length, max);

/// A length `len` of at most `max`, as [memoryCount] says it.
({String line, bool over})? count(int len, int max) {
  if (len < max * 0.8) return null;
  final number = NumberFormat.decimalPattern("en");
  final line = "${number.format(len)} of ${number.format(max)}";
  final over = len - max;
  return over > 0
      ? (line: "$line, ${number.format(over)} over", over: true)
      : (line: line, over: false);
}

/// Who changed a memory last, and when: "Changed by your agent at 9:14 AM".
String? changedLine(ChangeView? changed, {DateTime? now}) {
  if (changed == null) return null;
  final by = switch (changed.by) {
    ChangeAuthor.agent => "your agent",
    ChangeAuthor.user => "you",
  };
  return "Changed by $by at ${date_format.formatWhen(changed.at, now: now)}";
}

/// The tools that change a home's memory.
const Set<String> memoryTools = {"remember", "edit_memory"};
