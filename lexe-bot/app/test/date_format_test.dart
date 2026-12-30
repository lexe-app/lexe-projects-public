// Times and dates in a locale's own words and order. (`intl` puts a narrow
// no-break space before AM and PM.)

import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/date_format.dart' as date_format;

void main() {
  setUpAll(date_format.initializeDateLocaleData);

  final now = DateTime(2026, 11, 13, 18);
  int at(DateTime when) => when.millisecondsSinceEpoch;

  test("formatWhen gives the time today, else the day too", () {
    final today = at(DateTime(2026, 11, 13, 15, 41));
    final earlier = at(DateTime(2026, 11, 6, 9, 5));
    expect(
      date_format.formatWhen(today, now: now, locale: "en_US"),
      "3:41\u202fPM",
    );
    expect(
      date_format.formatWhen(earlier, now: now, locale: "en_US"),
      "Nov 6, 9:05\u202fAM",
    );
    expect(date_format.formatWhen(today, now: now, locale: "fr"), "15:41");
    expect(
      date_format.formatWhen(earlier, now: now, locale: "fr"),
      "6 nov., 09:05",
    );
    // Vietnamese puts the time first.
    expect(
      date_format.formatWhen(earlier, now: now, locale: "vi"),
      "9:05 6 thg 11",
    );
  });

  test("formatWeekdayAndTime gives the weekday and the time in a zone", () {
    final evening = DateTime.utc(2026, 12, 16, 19, 4).millisecondsSinceEpoch;
    const chicago = -6 * 3600;
    expect(
      date_format.formatWeekdayAndTime(evening, chicago, locale: "en_US"),
      "Wednesday, 1:04\u202fPM",
    );
    expect(
      date_format.formatWeekdayAndTime(evening, 9 * 3600, locale: "fr"),
      "jeudi, 04:04",
    );
  });

  test("formatRelativeTime counts back a week, then gives the day", () {
    String relative(DateTime when, String locale) =>
        date_format.formatRelativeTime(at(when), now: now, locale: locale);
    expect(relative(DateTime(2026, 11, 13, 17, 59, 30), "en_US"), "now");
    expect(relative(DateTime(2026, 11, 13, 17, 55), "en_US"), "5m ago");
    expect(relative(DateTime(2026, 11, 13, 15), "en_US"), "3h ago");
    expect(relative(DateTime(2026, 11, 11, 18), "en_US"), "2d ago");
    expect(relative(DateTime(2026, 11, 2), "en_US"), "Nov 2");
    expect(relative(DateTime(2026, 11, 2), "fr"), "2 nov.");
  });

  test("formatDay gives the day, with the year if it isn't this one", () {
    String day(DateTime when, {bool utc = false, String locale = "en_US"}) =>
        date_format.formatDay(at(when), utc: utc, now: now, locale: locale);
    expect(day(DateTime(2026, 11, 12, 9)), "Nov 12");
    expect(day(DateTime(2025, 11, 12, 9)), "Nov 12, 2025");
    expect(day(DateTime(2025, 11, 12, 9), locale: "fr"), "12 nov. 2025");
    // In UTC, a day can be another than the local one.
    expect(day(DateTime.utc(2026, 11, 12, 23, 30), utc: true), "Nov 12");
    expect(day(DateTime.utc(2027, 1, 1), utc: true), "Jan 1, 2027");
  });

  test("formatDayAndTime gives the day, even today, and the time", () {
    String dayAndTime(DateTime when, {String locale = "en_US"}) =>
        date_format.formatDayAndTime(at(when), now: now, locale: locale);
    expect(dayAndTime(DateTime(2026, 11, 13, 9, 14)), "Nov 13, 9:14\u202fAM");
    expect(
      dayAndTime(DateTime(2025, 11, 12, 21, 5)),
      "Nov 12, 2025, 9:05\u202fPM",
    );
    // As the locale joins them: Vietnamese puts the time first.
    expect(
      dayAndTime(DateTime(2026, 11, 13, 9, 14), locale: "vi"),
      "9:14 13 thg 11",
    );
    expect(
      dayAndTime(DateTime(2025, 11, 12, 21, 5), locale: "vi"),
      "21:05 12 thg 11, 2025",
    );
  });

  test("formatDayOnOneLine and formatDayAndTimeOnOneLine keep each on a "
      "line", () {
    final day = at(DateTime(2027, 1, 5, 9));
    expect(
      date_format.formatDayOnOneLine(day, now: now, locale: "en_US"),
      "Jan\u00a05,\u00a02027",
    );
    // Only after the comma between the day and the time can it break.
    expect(
      date_format.formatDayAndTimeOnOneLine(
        at(DateTime(2026, 12, 17, 9)),
        now: now,
        locale: "en_US",
      ),
      "Dec\u00a017, 9:00\u202fAM",
    );
  });

  test("formatDayWithYearOnOneLine gives the day with its year, this one's "
      "too, on a line", () {
    String day(DateTime when, String locale) =>
        date_format.formatDayWithYearOnOneLine(at(when), locale: locale);
    final thisYear = DateTime(DateTime.now().year, 3, 2, 9);
    expect(day(thisYear, "en_US"), "Mar\u00a02,\u00a0${thisYear.year}");
    expect(day(DateTime(2025, 11, 12, 9), "en_US"), "Nov\u00a012,\u00a02025");
    expect(day(DateTime(2025, 11, 12, 9), "fr"), "12\u00a0nov.\u00a02025");
  });

  test("formatWaited counts from 5 s: seconds, then minutes, then hours", () {
    String? waited(Duration ago) =>
        date_format.formatWaited(at(now.subtract(ago)), now: now);
    expect(waited(const Duration(milliseconds: 4999)), isNull);
    expect(waited(const Duration(seconds: 5)), "5 s");
    expect(waited(const Duration(seconds: 59)), "59 s");
    expect(waited(const Duration(minutes: 1)), "1 min");
    expect(waited(const Duration(minutes: 1, seconds: 5)), "1 min 5 s");
    expect(waited(const Duration(minutes: 59, seconds: 59)), "59 min 59 s");
    expect(waited(const Duration(hours: 1)), "1 h");
    expect(
      waited(const Duration(hours: 1, minutes: 3, seconds: 59)),
      "1 h 3 min",
    );
  });

  test("formatUtcDay says the UTC day as one", () {
    String utcDay(DateTime when) =>
        date_format.formatUtcDay(at(when), now: now, locale: "en_US");
    expect(utcDay(DateTime.utc(2026, 11, 12, 23, 59)), "Nov 12, UTC");
    expect(utcDay(DateTime.utc(2025, 11, 12)), "Nov 12, 2025, UTC");
  });
}
