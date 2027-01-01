import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/credits_simple.dart'
    show balanceLine, composerLimit, refillWhen;

rs.CreditsSummary creditSummary({
  int left = 62,
  rs.CreditsStanding standing = const rs.NormalCreditsStanding(),
  rs.CreditsRefill? refill,
  rs.CreditsPlan plan = const rs.FreeCreditsPlan(),
  rs.CreditsAction action = rs.CreditsAction.none,
  rs.CreditsPlanPrice? planPrice = const rs.UsdCreditsPlanPrice(amount: r"$25"),
  int saved = 0,
  int owed = 0,
  int? dailyCredits = 100,
  bool computerSpent = false,
  int? trialWaiting,
}) => rs.CreditsSummary(
  left: left,
  standing: standing,
  refill: refill,
  action: action,
  plan: plan,
  planPrice: planPrice,
  planWeeklyCredits: 5000,
  weeklyLeft: 3000,
  saved: saved,
  owed: owed,
  dailyCredits: dailyCredits,
  computerSpent: computerSpent,
  trialWaiting: trialWaiting,
);

void main() {
  test("distinguishes a partial credit from a zero balance", () {
    for (final standing in const [
      rs.NormalCreditsStanding(),
      rs.LowCreditsStanding(),
    ]) {
      expect(
        balanceLine(creditSummary(left: 0, standing: standing)),
        "Under 1 credit left",
      );
    }
    expect(
      balanceLine(
        creditSummary(
          left: 0,
          standing: const rs.OutCreditsStanding(why: rs.WhyOut.usedUp),
        ),
      ),
      "Out of credits",
    );
  });

  test("names the refill on exhausted balances, when one is available", () {
    final at = DateTime(2026, 12, 31, 16).millisecondsSinceEpoch ~/ 1000;
    final now = DateTime(2026, 12, 31, 12);
    expect(
      composerLimit(
        creditSummary(
          standing: const rs.OutCreditsStanding(why: rs.WhyOut.daySpent),
          refill: rs.DailyCreditsRefill(at: at, credits: 100),
        ),
        now: now,
      ),
      "Out of credits. More at 4:00 PM.",
    );
    expect(
      composerLimit(
        creditSummary(
          standing: const rs.OutCreditsStanding(why: rs.WhyOut.usedUp),
          refill: rs.WeeklyCreditsRefill(at: at),
        ),
        now: now,
      ),
      "Out of credits. Weekly credits refill at 4:00 PM.",
    );
  });

  test("uses the local date across midnight", () {
    final midnight = DateTime(2027);
    final at = midnight.millisecondsSinceEpoch ~/ 1000;
    expect(
      refillWhen(at, now: midnight.subtract(const Duration(milliseconds: 1))),
      "tomorrow at 12:00 AM",
    );
    expect(refillWhen(at, now: midnight), "at 12:00 AM");
  });

  test("names the local date and year across the date line", () {
    final instant = DateTime.utc(2027, 1, 2, 3);
    final at = instant.millisecondsSinceEpoch ~/ 1000;
    final now = DateTime(2026, 12, 29);
    final expected = switch (instant.toLocal().timeZoneOffset.inHours) {
      14 => "Jan 2, 2027 at 5:00 PM", // Kiritimati
      -10 => "Jan 1, 2027 at 5:00 PM", // Honolulu
      _ => null,
    };
    if (expected != null) {
      expect(refillWhen(at, now: now), expected);
    } else {
      final local = DateTime(2027, 1, 2, 3);
      expect(
        refillWhen(local.millisecondsSinceEpoch ~/ 1000, now: now),
        "Jan 2, 2027 at 3:00 AM",
      );
    }
  });
}
