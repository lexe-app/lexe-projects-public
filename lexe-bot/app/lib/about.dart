// The words of what the user set about themselves: its fields in Settings,
// and the tool that changes it.

import 'package:app_rs_dart/ffi/app_rs.dart' as app_rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ChangeAuthor, ChangeView, zoneView;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/memory.dart' show count;

/// The tool that changes what the user set about themselves.
const String aboutTool = "set_about_user";

/// `zone`'s city, its region left out: "America/New_York" as "New York",
/// "America/Argentina/Buenos_Aires" as "Buenos Aires, Argentina".
String city(String zone) {
  final city = zone.split("/").skip(1).toList().reversed.join(", ");
  return city.isEmpty ? zone : city.replaceAll("_", " ");
}

/// A friendly name for a time zone, or its city if the picker has no name.
String zoneName(String zone) => zoneView(zone: zone)?.name ?? city(zone);

/// What the clock of `zone`, which goes by `name`, says at `now`: "It's
/// Wednesday, 1:04 PM in Central Time."; null if the zone database doesn't
/// know `zone`.
String? zoneClock(String name, String zone, DateTime now) {
  final unixMs = now.millisecondsSinceEpoch;
  final offset = app_rs.timeZoneOffset(zone: zone, unixMs: unixMs);
  if (offset == null) return null;
  final time = date_format.formatWeekdayAndTime(unixMs, offset);
  return "It's $time in $name.";
}

/// `name` on one line, as the core keeps a name: each run of space one.
String oneLine(String name) => name.trim().split(RegExp(r"\s+")).join(" ");

/// How much of a name of at most `max` characters `name` takes, as the core
/// counts a name's: from 80% of it on, "48 of 60", or past it "61 of 60, 1
/// over"; else null.
({String line, bool over})? nameCount(String name, int max) =>
    count(oneLine(name).runes.length, max);

/// When the agent changed `what` last, if it did: "Your agent changed the
/// name today at 3:12 PM."
String? agentChanged(String what, ChangeView? changed, {DateTime? now}) {
  if (changed == null || changed.by != ChangeAuthor.agent) return null;
  final at = DateTime.fromMillisecondsSinceEpoch(changed.at);
  final today = now ?? DateTime.now();
  final sameDay =
      at.year == today.year && at.month == today.month && at.day == today.day;
  final when = sameDay
      ? "today at ${date_format.formatWhen(changed.at, now: now)}"
      : "on ${date_format.formatDayAndTime(changed.at, now: now)}";
  return "Your agent changed the $what $when.";
}
