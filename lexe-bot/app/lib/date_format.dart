// Times and dates for the user's locale, with `intl`, as the Lexe app formats
// them (`public/app/lib/date_format.dart` in the Lexe monorepo).

import 'package:intl/date_symbol_data_local.dart' as date_symbol_data_local;
import 'package:intl/intl.dart' show DateFormat;

/// Loads every locale's names of months and days. Formatting in any locale
/// but `en_US` needs it first.
Future<void> initializeDateLocaleData() =>
    date_symbol_data_local.initializeDateFormatting();

/// The time if `unixMs` is today, else the day and the time, in local time:
/// "3:41 PM" or "Nov 13, 3:41 PM" in `en_US`.
String formatWhen(int unixMs, {DateTime? now, String? locale}) {
  final when = DateTime.fromMillisecondsSinceEpoch(unixMs);
  final today = now ?? DateTime.now();
  final sameDay =
      when.year == today.year &&
      when.month == today.month &&
      when.day == today.day;
  final format = sameDay
      ? DateFormat.jm(locale)
      : _withTime(DateFormat.MMMd(locale), locale);
  return format.format(when);
}

/// The time of day at `unixMs`, in local time: "4:00 PM" in `en_US`.
String formatTime(int unixMs, {String? locale}) =>
    DateFormat.jm(locale).format(DateTime.fromMillisecondsSinceEpoch(unixMs));

/// A time of day, `hour`:`minute`: "9:05 AM" in `en_US`, "09:05" in `en_GB`.
String formatTimeOfDay(int hour, int minute, {String? locale}) =>
    DateFormat.jm(locale).format(DateTime.utc(2000, 1, 1, hour, minute));

/// The weekday and the time of day at `unixMs` in a zone `offset` seconds
/// ahead of UTC: "Wednesday, 1:04 PM" in `en_US`, "mercredi, 13:04" in `fr`.
String formatWeekdayAndTime(int unixMs, int offset, {String? locale}) {
  final when = DateTime.fromMillisecondsSinceEpoch(
    unixMs + offset * 1000,
    isUtc: true,
  );
  final weekday = DateFormat.EEEE(locale).format(when);
  return "$weekday, ${DateFormat.jm(locale).format(when)}";
}

/// How long ago `unixMs` was: "now", "5m ago", "3h ago" or "2d ago" within a
/// week, else the day, "Nov 6" in `en_US`.
String formatRelativeTime(int unixMs, {DateTime? now, String? locale}) {
  final then = DateTime.fromMillisecondsSinceEpoch(unixMs);
  final ago = (now ?? DateTime.now()).difference(then);
  if (ago.inMinutes < 1) return "now";
  if (ago.inHours < 1) return "${ago.inMinutes}m ago";
  if (ago.inDays < 1) return "${ago.inHours}h ago";
  if (ago.inDays < 7) return "${ago.inDays}d ago";
  return DateFormat.MMMd(locale).format(then);
}

/// When `unixMs` was, at `now`, as words after a verb: "just now" under a
/// minute, "5 min ago" under an hour, "at 9:14 AM" earlier the same day, else
/// "on Nov 12", in `en_US`. A time after `now` is "just now".
String formatWhenAgo(int unixMs, {DateTime? now, String? locale}) {
  final when = DateTime.fromMillisecondsSinceEpoch(unixMs);
  final today = now ?? DateTime.now();
  final ago = today.difference(when);
  if (ago.inMinutes < 1) return "just now";
  if (ago.inHours < 1) return "${ago.inMinutes} min ago";
  final sameDay =
      when.year == today.year &&
      when.month == today.month &&
      when.day == today.day;
  return sameDay
      ? "at ${DateFormat.jm(locale).format(when)}"
      : "on ${formatDay(unixMs, now: today, locale: locale)}";
}

/// How long a wait that began at `sinceMs` has run: null under 5 s, then
/// "12 s", "1 min 5 s" or "2 h 3 min", as the web says it.
String? formatWaited(int sinceMs, {DateTime? now}) {
  final nowMs = (now ?? DateTime.now()).millisecondsSinceEpoch;
  final s = (nowMs - sinceMs) ~/ 1000;
  if (s < 5) return null;
  if (s < 60) return "$s s";
  final min = s ~/ 60;
  if (min < 60) return s % 60 == 0 ? "$min min" : "$min min ${s % 60} s";
  final h = min ~/ 60;
  return min % 60 == 0 ? "$h h" : "$h h ${min % 60} min";
}

/// The day `unixMs` falls on, in local time or in UTC: "Nov 12", or
/// "Nov 12, 2025" in another year than `now`'s, in `en_US`.
String formatDay(
  int unixMs, {
  bool utc = false,
  DateTime? now,
  String? locale,
}) {
  final when = DateTime.fromMillisecondsSinceEpoch(unixMs, isUtc: utc);
  return _dayFormat(when, now: now, locale: locale).format(when);
}

/// The day and the time `unixMs` falls on, in local time, joined as the
/// locale joins them: "Nov 12, 9:14 AM", with the year in another year than
/// `now`'s, in `en_US`.
String formatDayAndTime(int unixMs, {DateTime? now, String? locale}) {
  final when = DateTime.fromMillisecondsSinceEpoch(unixMs);
  final day = _dayFormat(when, now: now, locale: locale);
  return _withTime(day, locale).format(when);
}

/// `formatDay`, kept on one line: "Jan 5, 2027", its spaces unbreakable.
String formatDayOnOneLine(int unixMs, {DateTime? now, String? locale}) =>
    formatDay(unixMs, now: now, locale: locale).replaceAll(" ", "\u00a0");

/// The day `unixMs` falls on, in local time, always with its year and kept on
/// one line: "Nov 12, 2026" in `en_US`, its spaces unbreakable.
String formatDayWithYearOnOneLine(int unixMs, {String? locale}) =>
    DateFormat.yMMMd(locale)
        .format(DateTime.fromMillisecondsSinceEpoch(unixMs))
        .replaceAll(" ", "\u00a0");

/// `formatDayAndTime`, its day and its time each kept on one line:
/// "Dec 17, 9:00 AM" breaks only after the comma.
String formatDayAndTimeOnOneLine(int unixMs, {DateTime? now, String? locale}) =>
    formatDayAndTime(
      unixMs,
      now: now,
      locale: locale,
    ).replaceAll(RegExp("(?<!,) "), "\u00a0");

/// The format of `when`'s day, which names the year only if it isn't
/// `now`'s, taken in `when`'s zone.
DateFormat _dayFormat(DateTime when, {DateTime? now, String? locale}) {
  final today = now ?? DateTime.now();
  final year = when.isUtc ? today.toUtc().year : today.toLocal().year;
  return when.year == year ? DateFormat.MMMd(locale) : DateFormat.yMMMd(locale);
}

/// `day` and the time of day in one format, joined as `locale` joins a date
/// and a time: "Nov 12, 9:14 AM" in `en_US`, "9:14 12 thg 11" in `vi`.
DateFormat _withTime(DateFormat day, String? locale) {
  // The join of a medium date, as a short month's name makes one, where
  // `{1}` stands for the date and `{0}` for the time.
  final join = day.dateSymbols.DATETIMEFORMATS[2];
  final time = DateFormat.jm(locale);
  final pattern = join
      .replaceFirst("{1}", day.pattern!)
      .replaceFirst("{0}", time.pattern!);
  return DateFormat(pattern, locale);
}

/// The UTC day `unixMs` falls on, said as one: "Nov 12, UTC", as a day's sum
/// of charges is dated.
String formatUtcDay(int unixMs, {DateTime? now, String? locale}) =>
    "${formatDay(unixMs, utc: true, now: now, locale: locale)}, UTC";
