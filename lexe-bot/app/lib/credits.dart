// The words and decisions of the credit page, its Plan and Payment methods
// panels, and the credit line, as the web's `credits/` says them. Every
// amount is the core's words or StoreKit's, and every date `date_format`'s.
// Where the app takes no payment, as in the stores' builds, they say nothing
// that asks for one; where it sells through Apple, as on iOS, they ask only
// for Apple's.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ActivePlanStanding,
        AddCardIntent,
        AllowanceDrawnFrom,
        AllowanceView,
        AppleOutcome,
        AppleRenewal,
        BothDrawnFrom,
        BrokenPlanStanding,
        BuyCreditsIntent,
        CardPayWith,
        ComebackView,
        CompletingConnectState,
        ConnectBy,
        ConnectHow,
        ConnectView,
        ConnectedConnectState,
        CreditEntryView,
        CreditHistoryView,
        CreditKind,
        CreditsDrawnFrom,
        CreditsView,
        DrawnFrom,
        DuePlanStanding,
        DueView,
        EndedPlanStanding,
        ExpiredConnectState,
        ExpiredWalletStanding,
        FailedConnectState,
        FailedPaymentState,
        HomeKind,
        HomeView,
        Intent,
        InvoicePayWith,
        LexeConnectBy,
        LexeConnectHow,
        NoComputerHomeState,
        NwcConnectBy,
        NwcConnectHow,
        NwcWallet,
        OfferView,
        OpenConnectState,
        OpenPortalIntent,
        PaidPaymentState,
        PastedConnectBy,
        PayMethod,
        PayPlanIntent,
        PayWith,
        PaymentPurpose,
        PaymentView,
        Pays,
        PeriodView,
        PlanFailureView,
        ReadOnlyWalletStanding,
        ReadyPaymentState,
        ReadyPortalView,
        RejectedConnectState,
        RetryPlanIntent,
        RetryingPlanStanding,
        RetryingWalletStanding,
        RevokedWalletStanding,
        SetPlanMethodIntent,
        StartingConnectState,
        StartingPaymentState,
        StartingPortalView,
        TimedWords,
        UnknownPlanStanding,
        WalletKind,
        WalletPayWith,
        WalletView,
        WhyOut;
import 'package:intl/intl.dart' show NumberFormat;
import 'package:lexe_bot/apple.dart'
    show
        Adding,
        Answered,
        ApplePlan,
        Buying,
        NoneRestored,
        PlanRestored,
        Purchase,
        Restored,
        Unrestored,
        Unsent,
        Unsold,
        Waiting;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/widget/components.dart' show pays, takesPayment;
import 'package:lexe_bot/widget/markdown.dart' show pageLink;

// --- Out of credit --- //

/// Whether the account can run:
/// - `unread`: unknown, so neither the plan nor its want shows as fact;
/// - `start` or `comeBack`: not without its plan, to start, or to pay what
///   it owes on;
/// - `out`: not, for another reason, mostly its subscription credits used
///   up or its credit below zero;
/// - `ready`: it can.
enum Standing { unread, start, comeBack, out, ready }

Standing standing(CreditsView? credits) => switch (credits) {
  // The core shows no credit until its first read.
  null => Standing.unread,
  CreditsView(outOfCredit: false) => Standing.ready,
  CreditsView(whyOut: WhyOut.noPlan || WhyOut.broken) => Standing.start,
  CreditsView(whyOut: WhyOut.lapsed || WhyOut.ended || WhyOut.retrying) =>
    Standing.comeBack,
  _ => Standing.out,
};

/// Whether the account can't run without its plan.
bool needsPlan(Standing at) => at == Standing.start || at == Standing.comeBack;

/// Why the account is out of credit, in a few words, while it is. Null for
/// a reason this version doesn't know.
String? outWords(CreditsView credits) {
  if (!credits.outOfCredit) return null;
  return switch (credits.whyOut) {
    WhyOut.noPlan || WhyOut.broken => "No plan",
    WhyOut.lapsed || WhyOut.ended => "Plan lapsed",
    WhyOut.retrying => "Plan paused",
    WhyOut.usedUp => "Out of credits",
    WhyOut.belowZero => "Credit below zero",
    // The free tier's, whose own line the credit line shows.
    WhyOut.daySpent ||
    WhyOut.door ||
    WhyOut.signIn ||
    WhyOut.computerSpent => null,
    WhyOut.unknown || null => null,
  };
}

/// [outWords], or plain "Out of credit" while why isn't known.
String outLabel(CreditsView? credits) =>
    (credits == null ? null : outWords(credits)) ?? "Out of credit";

/// The credit line always on screen: on the free tier, what is left of the
/// day's credits; else why while out, else what the account may spend, the
/// week's subscription credits left and the extra ones.
String creditLine(CreditsView credits) =>
    credits.free?.line ?? outWords(credits) ?? credits.spendable;

/// `words` whole, with their time of day as the device writes it.
String timed(TimedWords words) {
  final at = words.at;
  final time = at == null ? "" : date_format.formatTime(at);
  return "${words.before}$time${words.after}";
}

// --- What may be spent --- //

/// What the credit page says first: on the free tier, the day's credits;
/// why the account can spend nothing, while it can't; or else what it may
/// spend now, and where that comes from.
sealed class Summary {
  const Summary();

  static Summary of(CreditsView credits) {
    if (credits.free case final free?) {
      final lead = free.lead;
      return SummaryFree(
        lead: lead == null ? credits.whyOutMessage : timed(lead),
        trial: free.trial,
      );
    }
    if (credits.whyOutMessage case final why?) return SummaryOut(why);
    return SummaryLeft(
      left: "You have ${credits.spendable}",
      from: credits.spendableFrom,
    );
  }
}

/// On the free tier, what is left of the day's credits, or why they don't
/// pay, then the trial's wait, each in the core's sentence.
final class SummaryFree extends Summary {
  const SummaryFree({required this.lead, required this.trial});

  final String? lead;
  final String? trial;
}

/// Why the account can spend nothing, in the core's sentence.
final class SummaryOut extends Summary {
  const SummaryOut(this.why);

  final String why;
}

/// What it may spend, `3,515 credits left`, and the core's sentence on
/// where that comes from.
final class SummaryLeft extends Summary {
  const SummaryLeft({required this.left, required this.from});

  final String left;
  final String? from;
}

// --- The plan --- //

/// The day `at` (unix seconds) falls on, kept on one line: `Jan 5, 2027`.
String _date(int at, DateTime? now) =>
    date_format.formatDayOnOneLine(at * 1000, now: now);

/// Its day and time, each kept on one line: `Dec 17, 9:00 AM`.
String _dateTime(int at, DateTime? now) =>
    date_format.formatDayAndTimeOnOneLine(at * 1000, now: now);

/// Which of its views the Plan panel shows: the plan on offer, without one
/// or once it broke; where it stands while paid for, due, or retried by
/// Apple; that it ended, to restart it; or that this version can't read it.
enum PlanKind { none, subscribed, ended, unknown }

PlanKind planKind(CreditsView credits) => switch (credits.plan?.standing) {
  null || BrokenPlanStanding() => PlanKind.none,
  ActivePlanStanding() ||
  DuePlanStanding() ||
  RetryingPlanStanding() => PlanKind.subscribed,
  EndedPlanStanding() => PlanKind.ended,
  UnknownPlanStanding() => PlanKind.unknown,
};

/// What a plan this version can't read says.
const unknownPlan = "Update lexe.bot to see the plan.";

/// The plan on offer to an account that starts it: what is paid now,
/// `$25`, unless StoreKit hasn't said yet; what that covers, `a month` or
/// the first months; what is paid after that and how it ends, if said; and
/// what the plan includes, a line each.
typedef PlanOffer = ({
  String? price,
  String covers,
  String? after,
  List<String> includes,
});

/// The plan to start, from `offer`, as Apple sells it, `apple`, where the
/// app sells through Apple. Where the app sells nothing, its price a month
/// alone: no months free, and no way to cancel.
PlanOffer planOffer(OfferView offer, {ApplePlan? apple}) {
  final price = planPriceOf(offer, apple: apple);
  final free = _firstFree(offer, apple);
  const cancel = "Cancel any time.";
  return (
    price: price,
    covers: free == 0 ? "a month" : "for your first ${_months(free)} months",
    after: switch (free) {
      _ when !sells(offer) => null,
      0 => cancel,
      _ when price == null => cancel,
      _ => "Then $price a month. $cancel",
    },
    includes: [
      "Your own cloud computer, storage included",
      "${offer.allowance} each week. We use these credits before your "
          "extra credits. Unused weekly credits don't roll over.",
    ],
  );
}

/// Over the offer, once a plan broke: when it ended and, where the cloud
/// home's computer was deleted since and `full`, when that was. Null
/// without one.
String? lastPlanLine(
  CreditsView credits,
  List<HomeView> homes, {
  bool full = true,
  DateTime? now,
}) {
  if (credits.plan?.standing case BrokenPlanStanding(:final on_)) {
    final ended = "Your last plan ended on ${_date(on_, now)}";
    final cloud = homes
        .where((home) => home.kind == HomeKind.cloud)
        .firstOrNull
        ?.state;
    if (full && cloud is NoComputerHomeState) {
      final deleted = _date(cloud.deletedAt, now);
      return "$ended, and Cloud's computer was deleted on $deleted. Your chats "
          "are kept.";
    }
    return "$ended.";
  }
  return null;
}

/// An ended plan's words: its headline, why, and when its computer goes.
typedef EndedWords = ({String headline, String? why, String deleted});

EndedWords endedWords(EndedPlanStanding ended, {DateTime? now}) {
  final on = _date(ended.on_, now);
  return (
    headline: ended.free
        ? "Your free plan ended on $on"
        : "Your plan ended on $on",
    why: ended.free ? null : "You turned off renewal.",
    deleted:
        "Cloud's computer and files will be deleted on or after "
        "${_date(ended.comeback.breaksAt, now)}, which can't be undone. Your "
        "chats won't be deleted.",
  );
}

/// Over Apple's button that restarts an ended plan: Apple's charge at
/// `price` pays for a month from its day, and its offer's `free` months
/// after it.
String appleRestartHint(String price, int free) =>
    "$price pays for the plan from today.${_firstMonths(free)}";

/// Over the restart's buttons: what its price pays for, from today.
String restartHint(ComebackView comeback, OfferView offer, {DateTime? now}) {
  final until = _date(comeback.paidUntil, now);
  final free = _firstMonths(_firstFree(offer, null));
  return "${comeback.price} pays for the plan from today until $until.$free";
}

/// Where a plan stands, first: while paid for, due, or retried by Apple.
String headline(CreditsView credits, {DateTime? now}) {
  switch (credits.plan?.standing) {
    case RetryingPlanStanding(:final since):
      return "Paused since ${_date(since, now)}";
    case DuePlanStanding(:final due):
      if (due.paused) return "Paused since ${_date(due.graceUntil, now)}";
      // Its payment is under way, as none failed yet.
      if (due.failure == null) return "Renews on ${_date(due.since, now)}";
      return "Payment due since ${_date(due.since, now)}";
    case ActivePlanStanding(:final until, :final free):
      final on = _date(until, now);
      if (appleRenews(credits)) return "Renews on $on";
      // Its renewal is off at Apple, and nothing else renews it.
      if (credits.plan?.apple == AppleRenewal.ends && !renews(credits)) {
        return "Ends on $on";
      }
      // Nothing to renew it with, it is paid, or free, until then.
      if (planPayer(credits) == null) {
        return "${free ? "Free" : "Paid"} until $on";
      }
      return "${renews(credits) ? "Renews" : "Ends"} on $on";
    default:
      return "";
  }
}

/// What the plan costs and gives, under where it stands, as Apple sells it,
/// `apple`, where the app sells through Apple.
String termsLine(OfferView offer, {ApplePlan? apple}) {
  final terms = switch (planPriceOf(offer, apple: apple)) {
    final price? => "The plan is $price a month, and includes ${offer.weekly}.",
    null => "The plan includes ${offer.weekly}.",
  };
  return "$terms${_firstMonths(_firstFree(offer, apple))}";
}

/// The plan's price a month where the app sells it: Apple's, which is null
/// until StoreKit says it, where it sells through Apple; else the offer's.
String? planPriceOf(OfferView offer, {ApplePlan? apple}) =>
    sellsThroughApple(offer) ? apple?.price : offer.planPrice;

/// The months free with a first payment where the app sells the plan: those
/// of Apple's offer to this Apple account, where it sells through Apple;
/// else the card's and the wallet's.
int _firstFree(OfferView offer, ApplePlan? apple) => sellsThroughApple(offer)
    ? (apple?.freeMonths ?? 0)
    : takesPayment
    ? offer.planFreeMonths
    : 0;

/// A plan's payment that is due, as its card says it: `bad` once paused,
/// else a warning; why it failed, when it is tried again, and whether it
/// was just now; and what follows, and when.
typedef DueCard = ({bool bad, String heading, List<String> said, String after});

/// The card of a plan that is due, once a try failed or it is paused; null
/// while its first payment is under way. `tried` says that "Retry now"
/// failed just now. Where the app takes no payment, a paused plan's card
/// says when its computer goes, not to pay by then.
DueCard? dueCard(DueView due, {required bool tried, DateTime? now}) {
  final failure = due.failure;
  if (failure == null && !due.paused) return null;
  final breaks = _date(due.breaksAt, now);
  return (
    bad: due.paused,
    heading: switch (failure) {
      final failure? => failureHeading(failure),
      null => "Your ${due.price} payment hasn't gone through.",
    },
    said: [
      if (failure != null) ..._failureLines(failure, now),
      if (tried) "We tried just now.",
    ],
    after: switch (due.paused) {
      true when takesPayment =>
        "Your agent can't run until the plan is paid. Pay by $breaks, or "
            "Cloud's computer and files will be deleted, which can't be "
            "undone. Your chats won't be deleted.",
      true =>
        "Your agent can't run until the plan is paid. If the plan isn't paid "
            "by $breaks, Cloud's computer and files will be deleted, which "
            "can't be undone. Your chats won't be deleted.",
      false =>
        "Everything stays working until ${_dateTime(due.graceUntil, now)}.",
    },
  );
}

/// A failed try's heading: what it was, and by which wallet or the card.
String failureHeading(PlanFailureView failure) => switch (failure.wallet) {
  final wallet? =>
    "Your ${failure.price} payment from $wallet didn't go through.",
  null => "Your ${failure.price} card payment didn't go through.",
};

/// Why a try failed, if said, and when it is tried again, if it is.
List<String> _failureLines(PlanFailureView failure, DateTime? now) => [
  ...reason(failure.why),
  switch (failure.nextAttemptAt) {
    null => "We've stopped trying by ourselves.",
    final next => "We'll try again ${retryWhen(next, now: now)}.",
  },
];

/// When a failed payment is tried again, its time kept on one line: `today
/// at 3:00 PM`, `tomorrow at 9:00 AM`, else `on Dec 20 at 9:00 AM`.
String retryWhen(int at, {DateTime? now}) {
  final when = DateTime.fromMillisecondsSinceEpoch(at * 1000);
  final time = date_format
      .formatTimeOfDay(when.hour, when.minute)
      .replaceAll(" ", "\u00a0");
  final today = now ?? DateTime.now();
  return switch (_daysUntil(at * 1000, today)) {
    0 => "today at $time",
    1 => "tomorrow at $time",
    _ => "on ${_date(at, today)} at $time",
  };
}

/// Under the choice of the plan's method: when what is picked pays.
String methodHint(CreditsView credits, {DateTime? now}) {
  final standing = credits.plan?.standing;
  if (standing is DuePlanStanding) {
    return "The payment method you pick pays what is due now, and the "
        "months after.";
  }
  // Renewal off stays so, unless the plan is free, which a pick renews.
  if (standing case ActivePlanStanding(
    renews: false,
    free: false,
  ) when credits.methods.plan != null) {
    return "Nothing is charged now, and renewal stays off.";
  }
  final until = standing is ActivePlanStanding ? standing.until : 0;
  return "Nothing is charged now. The payment method you pick pays "
      "${credits.offer.planPrice} on ${_date(until, now)}.";
}

/// Under the renewal's switch: what pays and when, or when the plan ends;
/// while due, only a payment under way says what pays. Where the app takes
/// no payment, nothing asks for a method, and the day a renewal that is off
/// ends the plan is [renewalEnds]', so only what is kept follows it. While
/// the plan has Apple's subscription, Apple's renewal: [appleRenewalLine].
String? renewalLine(CreditsView credits, {DateTime? now}) {
  if (appleRenewalLine(credits, now: now) case final apple?) return apple;
  final payer = planPayer(credits);
  switch (credits.plan?.standing) {
    case DuePlanStanding(:final due):
      if (due.failure != null || due.paused || payer == null) return null;
      return "${payer.name} is paying ${due.price}.";
    case ActivePlanStanding(:final until, :final breaksAt):
      final on = _date(until, now);
      if (payer == null) {
        if (!takesPayment) return null;
        return "Choose a payment method to keep the plan after $on.";
      }
      if (renews(credits)) {
        return "${payer.name} pays ${credits.offer.planPrice} on $on.";
      }
      final kept = switch (breaksAt) {
        null => "",
        final at =>
          " Cloud's computer and files are kept until ${_date(at, now)}.",
      };
      final ends = takesPayment ? "The plan ends on $on." : "";
      return "$ends$kept Your chats won't be deleted.".trimLeft();
    default:
      return null;
  }
}

/// Where the app takes no payment, a renewal that is off says in its
/// switch's place the day the plan ends, as nothing here turns it on: `Ends
/// on Jan 5`. Null where the switch shows, or without that day.
String? renewalEnds(CreditsView credits, {DateTime? now}) {
  if (takesPayment || renews(credits) || appleRenews(credits)) return null;
  return switch (credits.plan?.standing) {
    ActivePlanStanding(:final until) => "Ends on ${_date(until, now)}",
    _ => null,
  };
}

/// Turning renewal off while due ends the plan at once, once confirmed.
const endNow = (
  title: "End the plan now?",
  body:
      "The plan's paid time is over, so turning off renewal ends the plan "
      "at once.",
  confirmLabel: "End the plan",
);

/// The months free with a first payment, `free`, said after a price's line.
String _firstMonths(int free) => free == 0
    ? ""
    : " You get your first ${_months(free)} months for the price of one.";

/// How many months a first payment buys with `free` free ones, in words.
String _months(int free) => free == 1 ? "two" : "${free + 1}";

/// The line by a new chat's greeting while a free plan is in force and the
/// account has no chat yet, [freeTimeEnding]'s in its last days; null
/// otherwise.
String? freeTimeLine(CreditsView? credits, int chats, {DateTime? now}) {
  if (credits?.plan?.standing case ActivePlanStanding(
    free: true,
    :final until,
  ) when chats == 0) {
    final day = date_format.formatDay(until * 1000, now: now);
    return freeTimeEnding(credits, now: now) ??
        "lexe.bot is free for you until $day.";
  }
  return null;
}

/// How many days before its end a free plan says it is ending.
const _freeTimeEndingDays = 7;

/// In the last [_freeTimeEndingDays] days of a free plan that nothing would
/// renew, the line that says when it ends; null otherwise. Its days are the
/// device's, by its clock in its zone, as `date_format` dates them. Where the
/// app takes no payment, it doesn't ask for a method.
String? freeTimeEnding(CreditsView? credits, {DateTime? now}) {
  if (credits == null || renews(credits)) return null;
  if (credits.plan?.standing case ActivePlanStanding(
    free: true,
    :final until,
  )) {
    final today = now ?? DateTime.now();
    final at = until * 1000;
    final left = _daysUntil(at, today);
    if (left < 0 || left > _freeTimeEndingDays) return null;
    final ends = left == 0 ? "today" : date_format.formatDay(at, now: today);
    final ask = takesPayment ? " Add a payment method to keep the plan." : "";
    return "Your free plan ends $ends.$ask";
  }
  return null;
}

/// The days from `now`'s date to `unixMs`'s, in the local zone.
int _daysUntil(int unixMs, DateTime now) {
  // Each date's midnight read as UTC's, so a change of the clocks in between
  // doesn't shorten or lengthen a day.
  DateTime date(DateTime local) =>
      DateTime.utc(local.year, local.month, local.day);
  final at = DateTime.fromMillisecondsSinceEpoch(unixMs);
  return date(at).difference(date(now.toLocal())).inDays;
}

/// The line under this week's subscription credits' bar: how much is left,
/// or what is owed past them, and when they reset, by day and time in the
/// user's zone.
String allowanceLine(AllowanceView allowance, {DateTime? now}) {
  final reset = date_format.formatDayAndTime(
    allowance.resetsAt * 1000,
    now: now,
  );
  if (allowance.over case final over?) {
    return "Over by $over, paid first from next week's credits "
        "· $reset";
  }
  return allowance.usedUp
      ? "Used up · resets $reset"
      : "${allowance.left} of ${allowance.size} credits left · resets $reset";
}

// --- Apple --- //

/// Whether the app sells through Apple what `offer` names: the iOS app,
/// while lexe.bot sells through Apple.
bool sellsThroughApple(OfferView offer) =>
    pays == Pays.throughApple && offer.apple != null;

/// Whether the app sells the plan: by card and wallet, or through Apple.
bool sells(OfferView offer) => takesPayment || sellsThroughApple(offer);

/// Whether Apple renews the plan: its subscription renews, or Apple tries
/// again a charge that failed, or it stands in a way this version doesn't
/// know. Nothing else may renew it meanwhile.
bool appleRenews(CreditsView credits) => switch (credits.plan?.apple) {
  AppleRenewal.renews || AppleRenewal.retrying || AppleRenewal.unknown => true,
  AppleRenewal.ends || null => false,
};

/// What the plan's method says while Apple renews it.
const appStoreMethod = "App Store";

/// What the renewal says while the plan has Apple's subscription, null
/// without one: that Apple renews it; or, its renewal off at Apple, that a
/// card or a wallet renews it after, or where to turn Apple's back on.
String? appleRenewalLine(CreditsView credits, {DateTime? now}) {
  final plan = credits.plan;
  return switch ((plan?.apple, plan?.standing, planPayer(credits))) {
    (null, _, _) => null,
    (AppleRenewal.ends, ActivePlanStanding(:final until), final payer?)
        when renews(credits) =>
      "Paid through Apple until ${_date(until, now)}. After that "
          "${payer.name} renews it.",
    (AppleRenewal.ends, _, _) =>
      "Turn renewal back on in your App Store subscriptions.",
    _ => "Renews through the App Store.",
  };
}

/// Whether the renewal offers Apple's subscriptions, to cancel or renew the
/// plan there: while the plan has Apple's subscription, but for a card or a
/// wallet that renews it after, and Apple's retries, whose card offers them.
bool managesAtApple(CreditsView credits) => switch (credits.plan?.apple) {
  null || AppleRenewal.retrying => false,
  AppleRenewal.ends => !renews(credits),
  _ => true,
};

/// The card of a plan whose charge Apple tries again, as a due plan's card
/// says it.
DueCard? appleRetryCard(CreditsView credits, {DateTime? now}) {
  if (credits.plan?.standing case RetryingPlanStanding(:final breaksAt)) {
    return (
      bad: true,
      heading: "The App Store couldn't renew your plan.",
      said: const [
        "It is trying again. Check the payment method in your Apple account.",
      ],
      after:
          "Your agent can't run until the plan is renewed. If it isn't "
          "renewed by ${_date(breaksAt, now)}, Cloud's computer and files "
          "will be deleted, which can't be undone. Your chats won't be "
          "deleted.",
    );
  }
  return null;
}

/// Under Apple's button that renews a plan paid until `until`: what its
/// charge at `price` pays for, as Apple's month, and its offer's `free`
/// months after it, follow the months paid.
String appleRenewHint(String price, int free, int until, {DateTime? now}) {
  final from = _date(until, now);
  if (free == 0) {
    return "$price now pays for the month from $from, and the App Store "
        "renews it each month.";
  }
  return "$price now pays for ${_months(free)} months from $from, and the "
      "App Store renews it each month after.";
}

/// What a test build's purchase says, as its server refuses it.
const sandboxLine =
    "This is a test build of lexe.bot, so the purchase was a test: nothing "
    "was charged and nothing was added.";

/// What a purchase lexe.bot refused says.
const refusedLine =
    "lexe.bot couldn't accept this purchase, so nothing was added. Write to "
    "us at support@lexe.bot, or ask Apple for a refund.";

/// What a purchase or a restore says while lexe.bot can't add it yet, as
/// it was bought with an offer that lexe.bot doesn't read.
const unreadLine =
    "Apple took your payment, but lexe.bot hasn't added it yet. It tries "
    "again each time you open the app, so don't buy it again.";

/// What the plan says while the Apple account pays for another lexe.bot
/// account's plan, or once a purchase or a restore found it does.
const otherAccountLine =
    "This Apple account's plan belongs to another lexe.bot account, so "
    "nothing was added here.";

/// What a purchase of the plan or of a pack, `pack` its credit in words,
/// says under its button, and whether that is bad news; null while it says
/// nothing, as while Apple's sheet is open, or once the plan it bought
/// shows.
({String line, bool bad})? purchaseLine(Purchase purchase, {String? pack}) =>
    switch (purchase) {
      Buying() => null,
      Waiting() => (
        line:
            "Your purchase is waiting for approval, as from a parent or your "
            "bank. lexe.bot adds it once Apple approves it.",
        bad: false,
      ),
      Adding() => (line: "Adding it to your account…", bad: false),
      Answered(outcome: AppleOutcome.credited || AppleOutcome.already) =>
        pack == null ? null : (line: "$pack were added.", bad: false),
      Answered(outcome: AppleOutcome.otherAccount) => (
        line: pack == null
            ? otherAccountLine
            : "This purchase belongs to another lexe.bot account, so nothing "
                  "was added here.",
        bad: true,
      ),
      Answered(outcome: AppleOutcome.sandbox) => (line: sandboxLine, bad: true),
      Answered(outcome: AppleOutcome.refused) => (line: refusedLine, bad: true),
      Answered(outcome: AppleOutcome.unread) => (line: unreadLine, bad: false),
      Answered(outcome: AppleOutcome.unknown) => (
        line: "lexe.bot received the purchase.",
        bad: false,
      ),
      Unsent() => (
        line:
            "Your purchase went through at the App Store. lexe.bot adds it "
            "once it can reach its server.",
        bad: false,
      ),
      Unsold(:final error) when error.unfinished => (
        line:
            "An earlier purchase of this is still being added. Try again in "
            "a moment.",
        bad: true,
      ),
      Unsold(:final error) => (
        line: [
          "The App Store couldn't finish the purchase.",
          ...reason(error.why),
        ].join(" "),
        bad: true,
      ),
    };

/// What Restore purchases found, and whether that is bad news.
({String line, bool bad}) restoredLine(Restored restored) => switch (restored) {
  NoneRestored() => (
    line: "This Apple account has no lexe.bot subscription.",
    bad: false,
  ),
  PlanRestored(outcome: AppleOutcome.credited || AppleOutcome.already) => (
    line: "Your App Store subscription is linked to this account.",
    bad: false,
  ),
  PlanRestored(outcome: AppleOutcome.otherAccount) => (
    line: otherAccountLine,
    bad: true,
  ),
  PlanRestored(outcome: AppleOutcome.sandbox) => (line: sandboxLine, bad: true),
  PlanRestored(outcome: AppleOutcome.refused) => (line: refusedLine, bad: true),
  PlanRestored(outcome: AppleOutcome.unread) => (line: unreadLine, bad: false),
  PlanRestored(outcome: AppleOutcome.unknown) => (
    line: "lexe.bot received your App Store subscription.",
    bad: false,
  ),
  Unrestored() => (
    line:
        "The App Store or lexe.bot couldn't be reached, so nothing was "
        "restored. Try again in a moment.",
    bad: true,
  ),
};

// --- Payment methods --- //

/// A card or a wallet, as a list or a chooser shows it: its row's key,
/// `card` or `wallet:` and the wallet's id; what names it in an intent; the
/// connected wallet it is, null for the card; and whether it can be
/// charged.
typedef Method = ({
  String key,
  PayWith by,
  String name,
  WalletView? wallet,
  bool pays,
});

/// What a chooser's main button acts on.
sealed class Choice {
  const Choice();
}

/// A card or a wallet the account has.
final class MethodChoice extends Choice {
  const MethodChoice(this.method);

  final Method method;
}

/// A card to add on Stripe's page.
final class NewCardChoice extends Choice {
  const NewCardChoice();
}

/// A Lightning invoice, paid once.
final class InvoiceChoice extends Choice {
  const InvoiceChoice();
}

/// A chooser row's icon.
enum RowIcon { card, wallet, zap }

/// A row of a chooser: a method, or a way to add one, or to pay once. Its
/// key is a method's, or `new_card`, `connect` or `invoice`; its line says
/// what it is, or, for a method that can't pay, why not, and then it is
/// `off`.
typedef ChooserRow = ({
  String key,
  RowIcon icon,
  String name,
  String line,
  bool off,
});

/// The key of what `by` names: `card`, `wallet:3` or `invoice`.
String keyOf(PayWith by) => switch (by) {
  CardPayWith() => "card",
  WalletPayWith(:final id) => "wallet:$id",
  InvoicePayWith() => "invoice",
};

/// The account's methods, wallets first, oldest first, then the card.
List<Method> methodsOf(CreditsView credits) => [
  for (final wallet in credits.methods.wallets)
    (
      key: "wallet:${wallet.id}",
      by: WalletPayWith(id: wallet.id),
      name: wallet.name,
      wallet: wallet,
      pays: wallet.pays,
    ),
  if (credits.methods.card case final card?)
    (
      key: "card",
      by: const CardPayWith(),
      name: card.name,
      wallet: null,
      pays: true,
    ),
];

/// The method `by` names, if the account has it.
Method? methodOf(CreditsView credits, PayWith? by) {
  if (by == null) return null;
  final key = keyOf(by);
  return methodsOf(credits).where((method) => method.key == key).firstOrNull;
}

/// The method picked for the plan, if it can pay.
Method? planPayer(CreditsView credits) {
  final method = methodOf(credits, credits.methods.plan);
  return (method?.pays ?? false) ? method : null;
}

/// What `method` pays for: `Plan`, `Extra credits`, both or neither.
List<String> uses(CreditsView credits, Method method) => [
  for (final (by, use) in [
    (credits.methods.plan, "Plan"),
    (credits.methods.topUp, "Extra credits"),
  ])
    if (by != null && keyOf(by) == method.key) use,
];

/// Why a wallet can't pay, short, or null if it can, or if its standing is
/// one this version doesn't know.
String? cantPay(WalletView wallet) {
  if (wallet.pays) return null;
  return switch (wallet.standing) {
    RevokedWalletStanding() => "The connection was revoked",
    ExpiredWalletStanding() => "The connection has ended",
    ReadOnlyWalletStanding() => "Read only: staging can't charge a Lexe wallet",
    _ => null,
  };
}

/// What the methods' list says with none; it may wait for the plan. Where
/// the app takes no payment, only that there is none.
String noMethodsLine(CreditsView credits) => switch (credits.plan?.standing) {
  _ when !takesPayment => "None yet.",
  ActivePlanStanding() ||
  DuePlanStanding() ||
  RetryingPlanStanding() ||
  UnknownPlanStanding() => "None yet.",
  EndedPlanStanding() =>
    "None yet. You can add a payment method now, or when you restart the "
        "plan.",
  _ =>
    "None yet. You can add a payment method now, or when you start the plan.",
};

/// The rows of a chooser: each method, then a card to add, if the offer
/// takes one and none is saved, a wallet to connect, if it takes wallets,
/// and with `invoice` an invoice, if it takes one. With `onlyNew`, only
/// what may be added.
List<ChooserRow> chooserRows(
  CreditsView credits, {
  bool onlyNew = false,
  bool invoice = false,
}) {
  final can = credits.can;
  return [
    if (!onlyNew)
      for (final method in methodsOf(credits))
        (
          key: method.key,
          icon: method.wallet == null ? RowIcon.card : RowIcon.wallet,
          name: method.name,
          line: switch (method.wallet) {
            final wallet? => cantPay(wallet) ?? "Bitcoin wallet",
            null => "Card, through Stripe",
          },
          off: !method.pays,
        ),
    if (can.addCard)
      (
        key: "new_card",
        icon: RowIcon.card,
        name: "Add a card",
        line: "On Stripe's page",
        off: false,
      ),
    if (can.connectWallet)
      (
        key: "connect",
        icon: RowIcon.wallet,
        name: "Connect a wallet",
        line: "Lexe, Alby Go, Zeus and others",
        off: false,
      ),
    if (invoice && can.invoice)
      (
        key: "invoice",
        icon: RowIcon.zap,
        name: "Pay an invoice",
        line: "Once, from any Lightning wallet",
        off: false,
      ),
  ];
}

/// The row a chooser starts on: the one picked for its purpose before, if
/// it can pay, else the first that can; null if none can.
String? firstRow(List<ChooserRow> rows, PayWith? picked) {
  final open = rows.where((row) => !row.off);
  final key = picked == null ? null : keyOf(picked);
  return (open.where((row) => row.key == key).firstOrNull ?? open.firstOrNull)
      ?.key;
}

/// The row of what `payment` pays with, if a chooser has it: the card,
/// saved or not, the wallet of its name, or the invoice.
String? paymentKey(CreditsView credits, PaymentView payment) =>
    switch (payment.method) {
      PayMethod.card => credits.methods.card == null ? "new_card" : "card",
      PayMethod.invoice => "invoice",
      _ =>
        methodsOf(credits)
            .where(
              (method) =>
                  method.wallet != null && method.name == payment.wallet,
            )
            .firstOrNull
            ?.key,
    };

/// What row `key` chooses, if it chooses anything.
Choice? choiceOf(CreditsView credits, String key) {
  if (key == "new_card") return const NewCardChoice();
  if (key == "invoice") return const InvoiceChoice();
  final method = methodsOf(
    credits,
  ).where((method) => method.key == key).firstOrNull;
  return method == null ? null : MethodChoice(method);
}

/// What `choice` pays with.
PayWith payWith(Choice choice) => switch (choice) {
  MethodChoice(:final method) => method.by,
  NewCardChoice() => const CardPayWith(),
  InvoiceChoice() => const InvoicePayWith(),
};

/// Whether `choice` pays on Stripe's page: the card, saved or not. The
/// web's `onStripe` of a choice, as [onStripe] is the credit's here.
bool paysOnStripe(Choice choice) => payWith(choice) is CardPayWith;

/// A payment's button for `choice`, of `price`: a wallet pays at once, and
/// the card on Stripe's page.
String payLabel(Choice choice, String price) => switch (choice) {
  MethodChoice(:final method) when method.wallet != null =>
    "Pay $price with ${method.name}",
  _ => "Continue to Stripe",
};

/// The plan's method's button, while nothing is due: it charges nothing.
String useLabel(Choice choice) => switch (choice) {
  MethodChoice(:final method) => "Use ${method.name}",
  _ => "Continue to Stripe",
};

/// Extra credits' button for `choice`, of `price` once the amount is
/// allowed: an invoice shows, the card goes through Stripe's page, and a
/// wallet pays at once.
String extraLabel(Choice choice, String? price) => switch (choice) {
  InvoiceChoice() => "Show the invoice",
  MethodChoice(:final method) when method.wallet != null => switch (price) {
    final price? => "Pay $price with ${method.name}",
    null => "Pay with ${method.name}",
  },
  _ => "Continue to Stripe",
};

/// What disconnecting `method` asks first: whether the plan then ends, as
/// it renews with it, on its end or at once, if its months are over. Where
/// the app takes no payment, it doesn't ask for another method.
({String title, String body}) disconnectConfirm(
  CreditsView credits,
  Method method, {
  DateTime? now,
}) {
  final renewsWith = renews(credits) && planPayer(credits)?.key == method.key;
  final when = switch (credits.plan?.standing) {
    ActivePlanStanding(:final until) =>
      "on ${date_format.formatDayOnOneLine(until * 1000, now: now)}",
    _ => "at once",
  };
  final another = takesPayment
      ? " unless you choose another payment method"
      : "";
  final ends = renewsWith
      ? "The plan renews with ${method.name}, so disconnecting ends the "
            "plan $when$another. "
      : "";
  return (
    title: "Disconnect ${method.name}?",
    body: "${ends}Revoke the connection in your wallet too.",
  );
}

/// Whether the plan renews: its switch is on, as it is while due, and its
/// method can pay.
bool renews(CreditsView credits) {
  final on = switch (credits.plan?.standing) {
    DuePlanStanding() => true,
    ActivePlanStanding(:final renews) => renews,
    _ => false,
  };
  return on && planPayer(credits) != null;
}

// --- Extra credits --- //

/// Extra credits' amount as the user types it in dollars, `25` or `25.50`,
/// in cents; null if it isn't one. This is the one place the app reads
/// money, to send the core its cents.
int? centsOf(String dollars) {
  // A longer amount could overflow `int` and wrap into an allowed one, so
  // read at most twelve digits of dollars, far past any amount allowed.
  final typed = RegExp(
    r"^(\d{1,12})(?:\.(\d{1,2}))?$",
  ).firstMatch(dollars.trim());
  if (typed == null) return null;
  final cents = int.parse((typed[2] ?? "").padRight(2, "0"));
  return int.parse(typed[1]!) * 100 + cents;
}

/// What the amount field starts at: the amount the offer suggests.
String startingDollars(OfferView offer) {
  final cents = offer.topUpDefaultCents;
  final (dollars, part) = (cents ~/ 100, cents % 100);
  if (part == 0) return "$dollars";
  return "$dollars.${part.toString().padLeft(2, "0")}";
}

/// Whether `cents` is an amount the offer allows; the core checks again.
bool allowed(int? cents, OfferView offer) =>
    cents != null &&
    cents >= offer.topUpMinCents &&
    cents <= offer.topUpMaxCents;

/// Extra credits can be bought while the plan is paid or in its grace period.
bool extraActive(CreditsView credits) => switch (credits.plan?.standing) {
  ActivePlanStanding() => true,
  DuePlanStanding(:final due) => !due.paused,
  _ => false,
};

/// On Free the core explains the balance only from one whole credit.
bool showsExtra(CreditsView credits) {
  if (credits.free case final free?) return free.balance != null;
  return extraActive(credits) || credits.balanceMicro > 0;
}

/// What extra credits pay for, or when they can be spent again.
String extraAbout(CreditsView credits) {
  if (extraActive(credits)) {
    return "Extra credits are used once this week's credits run out, and never "
        "expire.";
  }
  if (credits.free?.balance case final balance?) return balance;
  return credits.plan?.standing is DuePlanStanding
      ? "Extra credits are kept, and work again once the plan is paid."
      : "Extra credits are kept, and work again with a plan.";
}

/// Out of credit for want of credits, as no plan or a lapsed one isn't.
bool lacking(CreditsView credits) =>
    credits.outOfCredit && credits.balanceMicro <= 0;

// --- Payments --- //

/// Whether `intent` opens Stripe's page: the portal, a card to save, or a
/// payment by card. "Retry now" opens none, as the saved card pays it.
bool opensStripe(Intent intent, CreditsView credits) => switch (intent) {
  OpenPortalIntent() || AddCardIntent() => true,
  PayPlanIntent(:final by) || BuyCreditsIntent(:final by) => by is CardPayWith,
  // A saved card is picked at once; else it is saved on Stripe's page.
  SetPlanMethodIntent(:final by) =>
    by is CardPayWith && credits.methods.card == null,
  RetryPlanIntent() || _ => false,
};

/// What a paid payment says: the plan's new end, a payment method saved,
/// or what was bought.
String paidWords(PaymentView payment, {DateTime? now}) {
  if (payment.purpose == PaymentPurpose.topUp) {
    return "Paid. ${payment.buys} were added.";
  }
  if (payment.purpose == PaymentPurpose.card || payment.price == null) {
    return "Your payment method is saved.";
  }
  return switch (payment.state) {
    PaidPaymentState(:final paidUntil?) =>
      "Paid. The plan is paid until "
          "${date_format.formatDay(paidUntil * 1000, now: now)}.",
    _ => "Paid.",
  };
}

/// What a failed payment says, in red: what didn't go through, by which
/// wallet or the card, then why, if said.
({String heading, List<String> lines}) failureWords(PaymentView payment) {
  final why = switch (payment.state) {
    FailedPaymentState(:final why) => why,
    _ => null,
  };
  return (heading: _failedHeading(payment), lines: reason(why));
}

String _failedHeading(PaymentView payment) {
  if (payment.purpose == PaymentPurpose.card) return "The card wasn't added.";
  final price = payment.price;
  final what = price == null ? "Your payment" : "Your $price payment";
  return switch ((payment.method, payment.wallet)) {
    (PayMethod.card, _) when price != null =>
      "Your $price card payment didn't go through.",
    (PayMethod.card, _) => "Your card payment didn't go through.",
    (PayMethod.wallet, final wallet?) =>
      "$what from $wallet didn't go through.",
    _ => "$what didn't go through.",
  };
}

/// What shows while `payment` starts: Stripe's page opening, or else.
String startingLine(PaymentView? payment) =>
    payment == null || payment.method == PayMethod.card
    ? "Opening Stripe…"
    : "Starting…";

/// While a wallet is charged: the charge, and its sats once known.
List<String> chargingLines(PaymentView payment) => [
  "Charging your wallet…",
  if (payment.sats case final sats?) satsWords(sats),
];

/// A charge with no answer: it may have gone through.
List<String> unconfirmedLines({required bool cantCheck}) => [
  "lexe.bot's server didn't respond, so this charge may or may not have "
      "gone through. Checking again never charges twice.",
  if (cantCheck)
    "This message stays until lexe.bot can check your credit again.",
];

/// What an invoice asks for: `2,500 sats ($25)`.
String invoiceAmount(PaymentView payment, int sats) => switch (payment.price) {
  final price? => "${satsWords(sats)} ($price)",
  null => satsWords(sats),
};

/// An amount in sats, in the user's locale: "41,234 sats", or "1 sat".
String satsWords(int sats) {
  final unit = sats == 1 ? "sat" : "sats";
  return "${NumberFormat.decimalPattern().format(sats)} $unit";
}

/// How long is left until `expiresAt`, unix seconds, as minutes and
/// seconds: "9:05", and "0:00" once it is past.
String timeLeft(int expiresAt, {DateTime? now}) {
  final at = DateTime.fromMillisecondsSinceEpoch(expiresAt * 1000);
  final left = at.difference(now ?? DateTime.now());
  final seconds = left.isNegative ? 0 : (left.inMilliseconds / 1000).ceil();
  return "${seconds ~/ 60}:${(seconds % 60).toString().padLeft(2, "0")}";
}

/// What an expired payment says: its invoice's, its charge's or its page's.
String expiredLine(PaymentView payment) => switch (payment.method) {
  PayMethod.invoice => "This invoice expired unpaid.",
  PayMethod.wallet => "This charge expired unpaid.",
  _ => "The payment page expired. Nothing was charged.",
};

// --- Wallets --- //

/// The NWC wallets the app offers to connect, as lexe-router's picker
/// orders them. Coinos and Alby Hub approve on their page, whose way back
/// into the app needs a universal link, so the app leaves them out.
const offeredWallets = [
  NwcWallet.albyGo,
  NwcWallet.zeus,
  NwcWallet.primal,
  NwcWallet.other,
];

/// Where an NWC wallet makes a connection string to paste, as lexe-router's
/// picker says it, or null for one that approves a link in its app or on its
/// page.
String? pasteHint(NwcWallet wallet) => switch (wallet) {
  NwcWallet.zeus =>
    "In Zeus, open Tools → Nostr Wallet Connect service, create a "
        "connection and copy the connection string.",
  NwcWallet.primal =>
    "In Primal, open Settings → Wallet → Connected Apps, create a "
        "connection and copy the connection string.",
  NwcWallet.other =>
    "Create a connection for lexe.bot in your wallet, and paste the "
        "connection string here.",
  NwcWallet.alby || NwcWallet.albyGo || NwcWallet.coinos => null,
};

/// An NWC wallet's name, as lexe-router's picker says it.
String nwcName(NwcWallet wallet) => switch (wallet) {
  NwcWallet.alby => "Alby Hub",
  NwcWallet.albyGo => "Alby Go",
  NwcWallet.coinos => "Coinos",
  NwcWallet.primal => "Primal",
  NwcWallet.zeus => "Zeus",
  NwcWallet.other => "Other wallet",
};

/// What starts a flow again: its wallet's flow, or the paste, whose wallets
/// the user picks from, as no string is kept.
sealed class Again {
  const Again();
}

/// The same flow again, by `how`.
final class AgainFlow extends Again {
  const AgainFlow(this.how);

  final ConnectHow how;

  @override
  bool operator ==(Object other) => other is AgainFlow && other.how == this.how;

  @override
  int get hashCode => this.how.hashCode;
}

/// The paste again, empty.
final class AgainPaste extends Again {
  const AgainPaste();
}

/// What a flow shows in the wallet options' place.
sealed class FlowPanel {
  const FlowPanel();
}

/// Under way, with nothing to do.
final class BusyFlow extends FlowPanel {
  const BusyFlow(this.line);

  final String line;
}

/// Waiting for the user's approval, until `expiresAt` (unix seconds): `link`
/// as a QR code to scan, or a wallet's `page` to approve on, which `open`
/// opens, as `ask` says. `grants` says what approving lets lexe.bot do.
final class OpenFlow extends FlowPanel {
  const OpenFlow({
    required this.link,
    required this.ask,
    required this.grants,
    required this.expiresAt,
    required this.open,
    required this.page,
  });

  final String link;
  final String ask;
  final List<String> grants;
  final int expiresAt;
  final String open;
  final bool page;
}

/// Waiting for the user's approval at a web address that [pageLink]
/// refuses, which may open another host than it reads as, so the flow
/// neither shows nor opens it.
final class WithheldFlow extends FlowPanel {
  const WithheldFlow(this.line);

  final String line;
}

/// Ended without a wallet; `again` starts the same flow, or the paste
/// again; none for a flow another page started.
final class EndedFlow extends FlowPanel {
  const EndedFlow(this.lines, this.again);

  final List<String> lines;
  final Again? again;
}

/// The flow's panel, or null once connected, as the wallet then shows.
FlowPanel? flowPanel(ConnectView connect, OfferView offer) {
  // The next step goes last, and only where the flow can start again.
  EndedFlow ended(List<String> lines, [String? next]) {
    final again = _connectAgain(connect.by);
    return EndedFlow([
      ...lines,
      if (again != null && next != null) next,
    ], again);
  }

  return switch (connect.state) {
    StartingConnectState() => const BusyFlow("Starting…"),
    CompletingConnectState() => const BusyFlow("Finishing the connection…"),
    OpenConnectState(:final link, :final expiresAt) => _openFlow(
      connect.by,
      link,
      expiresAt,
      offer,
    ),
    ConnectedConnectState() => null,
    RejectedConnectState(:final why) => ended([
      why ?? "Couldn't connect the wallet.",
    ], "Try again, or choose another wallet."),
    ExpiredConnectState() => ended([
      "The request timed out before it was approved.",
    ], "Try again, and approve the connection in your wallet."),
    FailedConnectState(:final error) => ended([error.message]),
  };
}

/// An open flow's panel: its words, and how its link opens.
FlowPanel _openFlow(ConnectBy by, String link, int expiresAt, OfferView offer) {
  final web = RegExp("^https?:", caseSensitive: false).hasMatch(link);
  if (web && pageLink(link) == null) {
    return const WithheldFlow(
      "This connection's link isn't a plain web address, so this app doesn't "
      "open the link.",
    );
  }
  final grants = by is LexeConnectBy
      ? _lexeGrants(readOnly: offer.lexeReadOnly)
      : _nwcGrants;
  // A wallet with no name of its own is the user's.
  final name = switch (by) {
    NwcConnectBy(wallet: final wallet?) when wallet != NwcWallet.other =>
      nwcName(wallet),
    _ => "your wallet",
  };
  // An NWC wallet's web page, rather than a link for its app.
  if (by is NwcConnectBy && web) {
    return OpenFlow(
      link: link,
      ask: "Approve the connection on $name's page",
      grants: grants,
      expiresAt: expiresAt,
      open: "Continue in $name",
      page: true,
    );
  }
  return OpenFlow(
    link: link,
    ask: "Scan with ${by is LexeConnectBy ? "the Lexe app" : name}",
    grants: grants,
    expiresAt: expiresAt,
    // Its link may open another app than the one picked.
    open: by is LexeConnectBy ? "Continue in Lexe" : "Continue in your wallet",
    page: false,
  );
}

/// What approving lets lexe.bot do with an NWC wallet. It says nothing of the
/// wallet's own features, such as a budget, as those aren't ours to promise.
const List<String> _nwcGrants = [
  "lexe.bot can charge this wallet for your plan and any extra credits you "
      "buy",
  "You won't have to approve each payment",
  "Nothing is charged yet",
];

/// What approving lets lexe.bot do with a Lexe wallet, which asks for a
/// monthly budget and counts fees toward it.
List<String> _lexeGrants({required bool readOnly}) => readOnly
    ? const [
        "lexe.bot can see your Lexe wallet and the wallet's balance",
        "lexe.bot can't charge the wallet on staging",
      ]
    : const [
        "lexe.bot can charge your Lexe wallet for your plan and any extra "
            "credits you buy",
        "You won't have to approve each payment",
        "lexe.bot can't charge more than the monthly budget you approve, fees "
            "included",
        "Nothing is charged yet",
      ];

/// When an open flow expires, as of `now`: "QR code expires in 9 minutes
/// (at 4:19 PM)", or "This request expires in …" for one approved on the
/// wallet's page.
String expiryLine(OpenFlow flow, {DateTime? now}) {
  final at = DateTime.fromMillisecondsSinceEpoch(flow.expiresAt * 1000);
  final left = at.difference(now ?? DateTime.now());
  final minutes = (left.inMilliseconds / 60000).round();
  final wait = switch (minutes) {
    _ when left < const Duration(minutes: 1) => "less than a minute",
    1 => "1 minute",
    _ => "$minutes minutes",
  };
  final what = flow.page ? "This request" : "QR code";
  final time = date_format.formatTimeOfDay(at.hour, at.minute);
  return "$what expires in $wait (at $time)";
}

/// What starts flow `by` again: its wallet's flow, or the paste.
Again? _connectAgain(ConnectBy by) => switch (by) {
  LexeConnectBy() => const AgainFlow(LexeConnectHow()),
  NwcConnectBy(:final wallet?) => AgainFlow(NwcConnectHow(wallet: wallet)),
  NwcConnectBy() => null,
  PastedConnectBy() => const AgainPaste(),
};

/// How "Connect again" connects `wallet`: Lexe's flow, or its NWC wallet's
/// by its name, numbered or not, as `Alby Go 2`, where the app offers that
/// wallet's flow; else the paste, whose wallets the user picks from, as for
/// a string pasted or a kind this version doesn't know.
Again againHow(WalletView wallet) {
  if (wallet.kind == WalletKind.lexe) return const AgainFlow(LexeConnectHow());
  final name = wallet.name.replaceFirst(RegExp(r" \d+$"), "");
  final nwc = offeredWallets
      .where((nwc) => nwcName(nwc) == name && pasteHint(nwc) == null)
      .firstOrNull;
  return nwc == null
      ? const AgainPaste()
      : AgainFlow(NwcConnectHow(wallet: nwc));
}

/// The wallet's kind, unless its name says it, and when it connected:
/// `Nostr Wallet Connect · Connected Nov 2`.
String walletSummary(WalletView wallet, {DateTime? now}) {
  final kind = switch (wallet.kind) {
    WalletKind.lexe => "Lexe",
    WalletKind.nwc => "Nostr Wallet Connect",
    WalletKind.other => null,
  };
  final day = date_format.formatDay(wallet.connectedAt * 1000, now: now);
  final named = kind?.toLowerCase() == wallet.name.toLowerCase();
  return kind != null && !named ? "$kind · Connected $day" : "Connected $day";
}

/// The line on why a wallet or a payment failed, if known. The words may be
/// the wallet's, Stripe's or the server's, so the line names none.
List<String> reason(String? why) =>
    why == null || why.isEmpty ? const [] : ["Reason: $why"];

/// What the wallet's connection and its standing say, under its name.
List<String> walletLines(WalletView wallet, {DateTime? now}) {
  String day(int at) => date_format.formatDay(at * 1000, now: now);
  final again = takesPayment
      ? " To pay with the wallet, connect the wallet again."
      : "";
  final standing = wallet.standing;
  return [
    if (wallet.expiresAt case final ends?
        when standing is! ExpiredWalletStanding)
      "This connection ends on ${day(ends)}.",
    ...switch (standing) {
      RetryingWalletStanding(:final why, :final at) => [
        "Couldn't charge the wallet for the plan. Trying again "
            "${date_format.formatDayAndTime(at * 1000, now: now)}.",
        ...reason(why),
      ],
      RevokedWalletStanding(:final why) => [
        "This connection was revoked, so lexe.bot can't charge the "
            "wallet.$again",
        ...reason(why),
      ],
      ExpiredWalletStanding() => [
        switch (wallet.expiresAt) {
          final ended? => "This connection ended on ${day(ended)}.$again",
          null => "This connection has ended.$again",
        },
      ],
      ReadOnlyWalletStanding() => const [
        "Read only: staging can't charge a Lexe wallet.",
      ],
      _ => const <String>[],
    },
  ];
}

/// Under the wallets to connect: that staging can't charge Lexe's.
String? connectHint(CreditsView credits) => credits.offer.lexeReadOnly
    ? "A Lexe wallet connects read only here, so staging can't charge it."
    : null;

// --- On the web --- //

/// What stands in the buttons that pay for `purpose` where the app takes no
/// payment: where the app may link to the web, what the web sells, and
/// otherwise that this app doesn't sell it. Beside Apple's buttons, only
/// what the web sells, where the app may link to it; else nothing.
String? onWebLine(
  PaymentPurpose purpose,
  OfferView offer, {
  required bool linked,
}) => switch ((purpose, linked)) {
  _ when sellsThroughApple(offer) && !linked => null,
  (PaymentPurpose.plan, _) when sellsThroughApple(offer) =>
    "Or ${offer.planPrice} a month on the web.",
  (PaymentPurpose.card, _) when sellsThroughApple(offer) =>
    "Or pay on the web.",
  (PaymentPurpose.topUp, _) when sellsThroughApple(offer) =>
    "Or buy any amount on the web.",
  (PaymentPurpose.plan || PaymentPurpose.card, true) =>
    "The plan is ${offer.planPrice} a month on the web.",
  (PaymentPurpose.topUp, true) => "Buy extra credits on the web.",
  (PaymentPurpose.plan || PaymentPurpose.card, false) =>
    "The plan can't be bought in this app.",
  (PaymentPurpose.topUp, false) => "Extra credits can't be bought in this app.",
};

// --- Stripe --- //

/// The link to Stripe's page: for the portal, a payment method saved
/// alone, or a payment.
String stripeLink(PaymentView? payment) => switch (payment) {
  null => "Manage on Stripe",
  PaymentView(price: null) => "Add the card on Stripe",
  _ => "Continue on Stripe",
};

/// Stripe's page to open now: a payment's or the portal's, once ready.
String? stripeUrl(CreditsView credits) =>
    switch ((credits.payment?.state, credits.portal)) {
      (ReadyPaymentState(:final url), _) => url,
      (_, ReadyPortalView(:final url)) => url,
      _ => null,
    };

/// Whether a page on Stripe is coming or open.
bool onStripe(CreditsView credits) =>
    switch ((credits.payment?.state, credits.portal)) {
      (StartingPaymentState() || ReadyPaymentState(), _) => true,
      (null, StartingPortalView() || ReadyPortalView()) => true,
      _ => false,
    };

/// Whether coming back to the app checks: a page on Stripe coming or open,
/// or the credit, while out of it with no payment shown, as a plan paid or
/// given elsewhere may have changed it.
bool checksOnReturn(CreditsView credits) =>
    onStripe(credits) || (credits.outOfCredit && credits.payment == null);

// --- History --- //

/// How many entries the history shows at first, so that the page stays short
/// for someone who didn't come for it; "Load more" then shows the whole page
/// that was read, and the next pages after that.
const firstEntries = 4;

/// What the history shows in place of its rows, if anything: the first page
/// on its way, the first page failed, or no entries at all.
enum HistoryShown {
  loading,
  failed,
  empty,
  entries;

  static HistoryShown of(CreditHistoryView? history) {
    if (history != null && history.entries.isNotEmpty) return entries;
    if (history == null || history.loading) return loading;
    return history.error != null ? failed : empty;
  }
}

/// What the kinds of charge are, under the history's heading, with what a
/// web search costs where the offer says.
String kindsNote(String? searchPrice) {
  final each = searchPrice == null ? "" : ", $searchPrice each";
  return "Cloud's computer is the time that the computer is awake, and the "
      "data that it sends. Models is what the AI models charge for your "
      "agent's replies, and what your agent's web searches cost$each.";
}

/// What an entry was: `Plan`, `Cloud's computer`.
String entryLabel(CreditEntryView entry) => switch (entry.kind) {
  CreditKind.payment => "Plan",
  CreditKind.topUp => "Extra credits",
  CreditKind.adjustment => "Adjustment",
  CreditKind.compute => "Cloud's computer",
  CreditKind.models => "Models",
  CreditKind.webSearch => "Web search",
  CreditKind.other => "Other",
};

/// When an entry was: for a day's sum, that UTC day, said as one, `Nov 12,
/// UTC`; else its local day and time, `Nov 12, 9:14 AM`.
String entryWhen(CreditEntryView entry, {DateTime? now}) {
  final at = entry.at * 1000;
  return entry.day
      ? date_format.formatUtcDay(at, now: now)
      : date_format.formatDayAndTime(at, now: now);
}

/// What a row says where its amount stands, beside it (what extra credits
/// bought paid) and under it.
typedef EntryAmount = ({String amount, String? paid, String? under});

EntryAmount entryAmount(CreditEntryView entry, {DateTime? now}) {
  String day(int at) => date_format.formatDay(at * 1000, now: now);
  return switch (entry.kind) {
    // A payment for the plan buys no credit: what it paid stands in the
    // amount's place, and the months it bought under it.
    CreditKind.payment => (
      amount: entry.paid ?? "",
      paid: null,
      under: switch (entry.period) {
        PeriodView(:final from, :final to) => "${day(from)} – ${day(to)}",
        null => null,
      },
    ),
    CreditKind.topUp => (
      amount: entry.amount ?? "",
      paid: entry.paid,
      under: _owed(entry),
    ),
    _ => (
      amount: entry.amount ?? entry.paid ?? "",
      paid: null,
      under: _drawnFrom(entry.from) ?? _owed(entry),
    ),
  };
}

/// What part of a credit paid what was owed, if any did.
String? _owed(CreditEntryView entry) => switch (entry.owed) {
  final owed? => "$owed paid what was owed",
  null => null,
};

/// Where a day's charge came from, unless it was all the credits.
String? _drawnFrom(DrawnFrom? from) => switch (from) {
  AllowanceDrawnFrom() => "from weekly credits",
  BothDrawnFrom(:final credits) =>
    "from weekly credits, and $credits from extra credits",
  CreditsDrawnFrom() || null => null,
};
