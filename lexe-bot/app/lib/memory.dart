// The words of what a home's agent remembers: its block in Settings, and the
// tools that change it.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ChangeAuthor, ChangeView, HomeView, MemoryEntryView;
import 'package:intl/intl.dart' show NumberFormat;
import 'package:lexe_bot/date_format.dart' as date_format;

/// The line under the block's heading, in `home`'s words for itself.
String memoryIntro(HomeView home) =>
    "Your agent keeps these memories from one chat to the next. Every new "
    "chat on ${home.name} starts with them.";

/// The days of `entry`: "Added Dec 17, 2026" and "Last came up Dec 27, 2026",
/// or one of them, where it has no other or both are the same day; none where
/// it has neither.
List<String> daysOf(MemoryEntryView entry, {String? locale}) {
  String? day(int? at) => at == null
      ? null
      : date_format.formatDayWithYearOnOneLine(at, locale: locale);
  final added = day(entry.recorded);
  final cameUp = day(entry.lastCameUp);
  return [
    if (added != null) "Added $added",
    if (cameUp != null && cameUp != added) "Last came up $cameUp",
  ];
}

/// How much of a limit of `max` a length `len` takes, from 80% of it on:
/// "7,412 of 8,000", or past it "8,123 of 8,000, 123 over"; else null.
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
const Set<String> memoryTools = {
  "remember",
  "edit_memory",
  "change_memory",
  "bump_memory",
  "forget_memory",
};
