// Twin of web/src/credits/simple.ts. Keep the wording in sync.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:intl/intl.dart' show NumberFormat;
import 'package:lexe_bot/date_format.dart'
    show formatDay, formatDayOnOneLine, formatTime;

/// The notice when Cloud's computer is spent but chat can continue.
const cloudComputerNotice =
    "Your cloud computer is out of credits. Chat can continue without it.";

/// Formats a credit count with its unit, for example "1,000 credits".
String countedCredits(int count) =>
    "${creditNumber(count)} ${count == 1 ? "credit" : "credits"}";

/// Formats a whole credit amount without its unit, defaulting to English.
String creditNumber(int count, {String locale = "en"}) =>
    NumberFormat.decimalPattern(locale).format(count);

/// Gives the refill's local time, for example "tomorrow at 4:00 PM".
String refillWhen(int at, {DateTime? now, bool keepDateTimeTogether = false}) {
  final ms = at * 1000;
  final refill = DateTime.fromMillisecondsSinceEpoch(ms);
  final today = (now ?? DateTime.now()).toLocal();
  // Compare calendar days across local clock changes.
  bool sameDay(DateTime day) =>
      refill.year == day.year &&
      refill.month == day.month &&
      refill.day == day.day;
  final plainTime = formatTime(ms).replaceAll("\u202f", " ");
  final time = keepDateTimeTogether
      ? plainTime.replaceAll(" ", "\u00a0")
      : plainTime;
  if (sameDay(today)) return "at $time";

  final tomorrow = DateTime(today.year, today.month, today.day + 1);
  final formatDate = keepDateTimeTogether ? formatDayOnOneLine : formatDay;
  final date = sameDay(tomorrow) ? "tomorrow" : formatDate(ms, now: today);
  return "$date at $time";
}

/// Gives the usable balance and its standing, for example "Only 8 credits left".
String balanceLine(rs.CreditsSummary summary) {
  final rs.CreditsSummary(:left, :standing) = summary;
  if (standing is rs.OutCreditsStanding) return "Out of credits";
  if (left == 0) return "Under 1 credit left";
  final lead = standing is rs.LowCreditsStanding ? "Only " : "";
  return "$lead${countedCredits(left)} left";
}

/// The short status shown beside the plan's heading on Credits.
String planStatus(rs.CreditsPlan plan) => switch (plan) {
  rs.FreeCreditsPlan() => "Free",
  rs.NoPlanCreditsPlan() => "No plan",
  rs.RenewsCreditsPlan() ||
  rs.EndsCreditsPlan() ||
  rs.ComplimentaryCreditsPlan() => "Active",
  rs.PaymentDueCreditsPlan(paused: false) => "Payment due",
  rs.PaymentDueCreditsPlan() || rs.AppleRetryingCreditsPlan() => "Paused",
  rs.EndedCreditsPlan() || rs.BrokenCreditsPlan() => "Ended",
  rs.UnknownCreditsPlan() => "Unknown",
};

/// The week's usage and the refill promised by the summary.
String? weeklyLine(
  rs.AllowanceView allowance,
  rs.CreditsRefill? refill, {
  DateTime? now,
}) {
  final lines = [
    if (allowance.over case final over?)
      "Over by $over, paid first from next week's credits."
    else if (allowance.usedUp)
      "Used up.",
    if (refill case rs.WeeklyCreditsRefill(:final at))
      "Refills ${refillWhen(at, now: now)}.",
  ];
  return lines.isEmpty ? null : lines.join(" ");
}

/// Gives a promised refill, for example "Back to 100 at 4:00 PM".
String? refillLine(
  rs.CreditsSummary summary, {
  DateTime? now,
  bool keepDateTimeTogether = false,
}) {
  final rs.CreditsSummary(:refill, :standing, :saved) = summary;
  String when(int at) =>
      refillWhen(at, now: now, keepDateTimeTogether: keepDateTimeTogether);
  switch (refill) {
    case null:
      return null;
    case rs.WeeklyCreditsRefill(:final at):
      return "Weekly credits refill ${when(at)}";
    case rs.DailyCreditsRefill(:final credits, :final at):
      final time = when(at);
      if (standing case rs.OutCreditsStanding(why: rs.WhyOut.daySpent)) {
        return "More $time";
      }
      final amount = creditNumber(credits);
      final lead = saved > 0 ? "Daily credits go back to" : "Back to";
      return "$lead $amount $time";
  }
}

/// Explains an out balance, for example "Your plan has lapsed."
String outReason(rs.CreditsSummary summary, {DateTime? now}) {
  final rs.CreditsSummary(:standing, :dailyCredits, :owed, :plan) = summary;
  if (standing is! rs.OutCreditsStanding) return "";
  return switch (standing.why) {
    rs.WhyOut.daySpent => switch (refillLine(summary, now: now)) {
      final refill? => "$refill.",
      null => "Today's credits are used up.",
    },
    rs.WhyOut.usedUp => switch (refillLine(summary, now: now)) {
      final refill? => "$refill.",
      null => "This week's credits are used up.",
    },
    rs.WhyOut.belowZero =>
      owed > 0
          ? "Your balance is ${countedCredits(owed)} below zero."
          : "Your balance is below zero.",
    rs.WhyOut.noPlan => "You need a plan to start a chat.",
    rs.WhyOut.door =>
      dailyCredits != null && dailyCredits > 0
          ? "Add an email address to get ${creditNumber(dailyCredits)} free credits each day."
          : "Add an email address to use free credits.",
    rs.WhyOut.signIn => "Your free credits were paused while you were away.",
    rs.WhyOut.computerSpent => "Your cloud computer is out of credits.",
    rs.WhyOut.lapsed =>
      plan is rs.PaymentDueCreditsPlan
          ? "Your plan is paused because payment is due."
          : "Your plan has lapsed.",
    rs.WhyOut.ended => "Your plan has ended.",
    rs.WhyOut.broken => "Your plan has ended and your cloud computer is gone.",
    rs.WhyOut.retrying =>
      "Your plan is paused while Apple retries your payment.",
    rs.WhyOut.unknown =>
      "Chat is unavailable because of a credit or plan problem.",
  };
}

/// Replaces the composer, for example "Out of credits. More at 4:00 PM."
String composerLimit(rs.CreditsSummary summary, {DateTime? now}) {
  final reason = outReason(summary, now: now);
  return switch (summary.standing) {
    rs.OutCreditsStanding(why: rs.WhyOut.daySpent || rs.WhyOut.usedUp) =>
      "Out of credits. $reason",
    _ => reason,
  };
}
