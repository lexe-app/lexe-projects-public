// The words and decisions of the credit page and its panels, as the web's
// `credits/` tests have them: from hand-made views, and from the fake's,
// over the real core. Where the app takes no payment, as on iOS, they say
// nothing that asks for one.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ActivePlanStanding,
        AddCardIntent,
        AllowanceDrawnFrom,
        AllowanceView,
        AsleepHomeState,
        BothDrawnFrom,
        BrokenPlanStanding,
        BuyCreditsIntent,
        CardPayWith,
        ChargingPaymentState,
        CheckPaymentIntent,
        ComebackView,
        CompletingConnectState,
        ConnectBy,
        ConnectState,
        ConnectView,
        ConnectWalletIntent,
        ConnectedConnectState,
        CreditEntryView,
        CreditHistoryView,
        CreditKind,
        CreditsDrawnFrom,
        CreditsView,
        DismissConnectIntent,
        DismissPaymentIntent,
        DrawnFrom,
        DuePlanStanding,
        DueView,
        EndedPlanStanding,
        ErrorKind,
        ErrorView,
        ExpiredConnectState,
        ExpiredPaymentState,
        ExpiredWalletStanding,
        FailedConnectState,
        FailedHomeState,
        FailedPaymentState,
        FailedPortalView,
        HomeConnectView,
        HomeFilesView,
        HomeKind,
        HomeSecretsView,
        HomeState,
        HomeView,
        Intent,
        InvoicePayWith,
        InvoicePaymentState,
        LexeConnectBy,
        LexeConnectHow,
        MemoryView,
        MoreCreditsIntent,
        NextComputer,
        NoComputerHomeState,
        NwcConnectBy,
        NwcConnectHow,
        NwcWallet,
        OfferView,
        OpenConnectState,
        OpenCreditsIntent,
        OpenPortalIntent,
        PaidPaymentState,
        PastedConnectBy,
        PayMethod,
        PayPlanIntent,
        PayWith,
        PaymentPurpose,
        PaymentState,
        PaymentView,
        PeriodView,
        PlainNewChatView,
        PlanFailureView,
        PlanMethodCreditsChange,
        PlanView,
        ReadOnlyWalletStanding,
        ReadyPaymentState,
        ReadyPortalView,
        ReadyWalletStanding,
        RefreshCreditsIntent,
        RejectedConnectState,
        RemoveWalletIntent,
        RetryPlanIntent,
        RetryingWalletStanding,
        RevokedWalletStanding,
        SetPlanMethodIntent,
        SetRenewalIntent,
        StartingConnectState,
        StartingPaymentState,
        StartingPortalView,
        TimedWords,
        UnconfirmedPaymentState,
        UnknownPlanStanding,
        UnknownWalletStanding,
        WakeIntent,
        WalletKind,
        WalletPayWith,
        WalletStanding,
        WalletView,
        WhyOut,
        topUpCreditWords;
import 'package:flutter/foundation.dart'
    show TargetPlatform, debugDefaultTargetPlatformOverride;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/credits.dart'
    show
        AgainFlow,
        AgainPaste,
        BusyFlow,
        Choice,
        EndedFlow,
        EntryAmount,
        FlowPanel,
        HistoryShown,
        InvoiceChoice,
        MethodChoice,
        NewCardChoice,
        OpenFlow,
        PlanKind,
        RowIcon,
        Standing,
        Summary,
        SummaryFree,
        SummaryLeft,
        SummaryOut,
        WithheldFlow,
        againHow,
        allowanceLine,
        allowed,
        cantPay,
        centsOf,
        chargingLines,
        checksOnReturn,
        choiceOf,
        chooserRows,
        connectHint,
        creditLine,
        disconnectConfirm,
        dueCard,
        endedWords,
        entryAmount,
        entryLabel,
        entryWhen,
        expiredLine,
        expiryLine,
        extraAbout,
        extraActive,
        extraLabel,
        failureWords,
        firstRow,
        flowPanel,
        freeTimeEnding,
        freeTimeLine,
        headline,
        invoiceAmount,
        keyOf,
        kindsNote,
        lacking,
        lastPlanLine,
        methodHint,
        methodOf,
        methodsOf,
        needsPlan,
        noMethodsLine,
        nwcName,
        offeredWallets,
        onStripe,
        onWebLine,
        opensStripe,
        outLabel,
        outWords,
        paidWords,
        pasteHint,
        payLabel,
        payWith,
        paymentKey,
        paysOnStripe,
        planKind,
        planOffer,
        planPayer,
        reason,
        renewalEnds,
        renewalLine,
        renews,
        restartHint,
        retryWhen,
        satsWords,
        showsExtra,
        standing,
        startingDollars,
        startingLine,
        stripeLink,
        stripeUrl,
        termsLine,
        timeLeft,
        unconfirmedLines,
        unknownPlan,
        useLabel,
        uses,
        walletLines,
        walletSummary;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/widget/components.dart' show forStore, takesPayment;
import 'package:lexe_bot/widget/homes.dart' show homeStatus;

import 'credit_views.dart';
import 'fake.dart';

/// Nov 14, 2026, at noon in the local zone.
final now = DateTime(2026, 11, 14, 12);

/// `when`, in unix seconds.
int secs(DateTime when) => when.millisecondsSinceEpoch ~/ 1000;

/// Noon on `day` of `month` of `year`, in the local zone, in unix seconds.
int noon(int month, int day, [int year = 2026]) =>
    secs(DateTime(year, month, day, 12));

/// Dec 4, 2026, at noon in the local zone, in unix seconds.
final dec4 = noon(12, 4);

/// Nov 14, 2026, at noon in the local zone, in unix seconds: [now].
final nov14 = noon(11, 14);

/// `words`, its spaces as a panel keeps a date on one line.
String kept(String words) => words.replaceAll(" ", "\u00a0");

/// A day of the fake's, whose clock is the machine's, as the page names it:
/// with its year once that isn't this one.
const fakeDay = r"\w{3} \d+(, \d{4})?";

/// [fakeDay], kept on one line.
const fakeKept = "\\w{3}\u00a0\\d+(,\u00a0\\d{4})?";

/// Runs `body` as on iOS, where the app takes no payment.
T onIos<T>(T Function() body) {
  debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
  try {
    return body();
  } finally {
    debugDefaultTargetPlatformOverride = null;
  }
}

/// [offerView], but as the rest says.
OfferView offerWith({
  int planFreeMonths = 0,
  bool lexeReadOnly = false,
  int topUpDefaultCents = 2500,
}) => OfferView(
  planPrice: offerView.planPrice,
  allowance: offerView.allowance,
  weekly: offerView.weekly,
  topUpMinCents: offerView.topUpMinCents,
  topUpMin: offerView.topUpMin,
  topUpDefaultCents: topUpDefaultCents,
  topUpDefault: offerView.topUpDefault,
  topUpMaxCents: offerView.topUpMaxCents,
  topUpMax: offerView.topUpMax,
  lexeReadOnly: lexeReadOnly,
  planFreeMonths: planFreeMonths,
  searchPrice: offerView.searchPrice,
);

/// A plan ended on `on`, as its renewal was off, or free, which one month
/// restarts.
PlanView endedPlan(int on, {bool free = false}) => planView(
  EndedPlanStanding(
    on_: on,
    free: free,
    comeback: const ComebackView(
      months: 1,
      price: r"$25",
      paidUntil: 0,
      breaksAt: 0,
    ),
  ),
);

/// The cloud home, as `state`.
HomeView cloudHome(HomeState state) => HomeView(
  id: "c",
  kind: HomeKind.cloud,
  name: "Cloud",
  selected: false,
  connections: const [],
  connectors: const [],
  connect: const HomeConnectView(),
  newChat: const PlainNewChatView(suggestions: []),
  files: const HomeFilesView(changesFiles: false, hasTrash: false),
  memory: const MemoryView(text: "", entries: [], len: 0, maxLen: 8000),
  secrets: const HomeSecretsView(kept: [], setsUses: false),
  state: state,
);

/// A try of the plan's payment that failed: by the Alby Hub, with too
/// little in it, tried again 2 hours after [now], unless it `retries` not.
PlanFailureView failure({
  String? wallet = "Alby Hub",
  String price = r"$25",
  String? why = "Not enough funds in your wallet.",
  bool retries = true,
}) => PlanFailureView(
  at: nov14,
  wallet: wallet,
  price: price,
  why: why,
  nextAttemptAt: retries ? nov14 + 2 * 3600 : null,
);

/// What `plan` owes, while due.
DueView dueOf(PlanView plan) => (plan.standing as DuePlanStanding).due;

/// A payment for extra credits, charged to a wallet, but as the rest says.
PaymentView payment({
  PaymentPurpose purpose = PaymentPurpose.topUp,
  PayMethod method = PayMethod.wallet,
  String? price = r"$25",
  String? buys = "25,000 credits",
  int? sats,
  PaymentState state = const ChargingPaymentState(),
  String? wallet,
}) => PaymentView(
  purpose: purpose,
  method: method,
  price: price,
  buys: buys,
  sats: sats,
  state: state,
  wallet: wallet,
);

CreditEntryView entry(
  CreditKind kind, {
  bool day = false,
  int micro = -1,
  String? amount = "−1 credit",
  String? paid,
  PeriodView? period,
  DrawnFrom? from,
  String? owed,
  String? note,
}) => CreditEntryView(
  kind: kind,
  at: secs(DateTime(2026, 11, 12, 9, 14)),
  day: day,
  micro: micro,
  amount: amount,
  paid: paid,
  period: period,
  from: from,
  owed: owed,
  note: note,
);

/// `panel`'s parts, in order, to compare: its kind, then its fields.
List<Object?>? said(FlowPanel? panel) => switch (panel) {
  null => null,
  BusyFlow(:final line) => ["busy", line],
  OpenFlow(
    :final link,
    :final ask,
    :final grants,
    :final expiresAt,
    :final open,
    :final page,
  ) =>
    ["open", link, ask, grants, expiresAt, open, page],
  WithheldFlow(:final line) => ["withheld", line],
  EndedFlow(:final lines, :final again) => ["ended", lines, again],
};

void main() {
  group("out of credit", () {
    test("the credit line says why while out of credit, else what may be "
        "spent", () {
      final cases = <WhyOut?, String>{
        WhyOut.noPlan: "No plan",
        WhyOut.broken: "No plan",
        WhyOut.lapsed: "Plan lapsed",
        WhyOut.ended: "Plan lapsed",
        WhyOut.usedUp: "Out of credits",
        WhyOut.belowZero: "Credit below zero",
        WhyOut.unknown: "0 credits",
        null: "17,345 credits",
      };
      for (final MapEntry(key: why, value: line) in cases.entries) {
        expect(creditLine(creditsView(why)), line, reason: "$why");
      }
    });

    test("says plain out of credit while why isn't known", () {
      expect(outWords(creditsView(null)), isNull);
      expect(outWords(creditsView(WhyOut.unknown)), isNull);
      expect(outLabel(null), "Out of credit");
      expect(outLabel(creditsView(WhyOut.unknown)), "Out of credit");
      expect(outLabel(creditsView(WhyOut.usedUp)), "Out of credits");
    });

    test("knows nothing until the credit is read", () {
      expect(standing(null), Standing.unread);
      expect(needsPlan(standing(null)), isFalse);
    });

    test("needs the plan without one, or with it lapsed", () {
      final cases = <WhyOut?, (Standing, bool)>{
        null: (Standing.ready, false),
        WhyOut.noPlan: (Standing.start, true),
        WhyOut.broken: (Standing.start, true),
        WhyOut.lapsed: (Standing.comeBack, true),
        WhyOut.ended: (Standing.comeBack, true),
        WhyOut.usedUp: (Standing.out, false),
        WhyOut.belowZero: (Standing.out, false),
        WhyOut.unknown: (Standing.out, false),
      };
      for (final MapEntry(key: why, value: (at, plan)) in cases.entries) {
        final read = standing(creditsView(why));
        expect((read, needsPlan(read)), (at, plan), reason: "$why");
      }
    });
  });

  group("the credit page's first lines, by the account's state", () {
    final resets = secs(DateTime(2026, 11, 16, 9));
    const usedUp =
        "This week's credits are used up. Buy extra credits to go on now, or "
        "wait for the weekly credits to reset.";
    const noPlan = "lexe.bot needs a plan to run. Start the plan to go on.";

    /// The account's credit, with the core's sentence `why` while out of it.
    CreditsView said({
      required String? why,
      required String spendable,
      required String? from,
    }) {
      final base = creditsView(
        why == null ? null : WhyOut.unknown,
        spendable: spendable,
        spendableFrom: from,
      );
      return CreditsView(
        balanceMicro: base.balanceMicro,
        balance: base.balance,
        spendable: base.spendable,
        spendableFrom: base.spendableFrom,
        worth: base.worth,
        outOfCredit: base.outOfCredit,
        whyOut: base.whyOut,
        whyOutMessage: why,
        methods: base.methods,
        can: base.can,
        offer: base.offer,
      );
    }

    // The core's words for each state, as its tests have them, and what the
    // page says first, then the subscription credits' line before their
    // reset. The web's `summary.test.ts` has the same rows.
    final states = [
      (
        state: "a fresh week",
        why: null,
        spendable: "5,000 credits",
        from:
            "5,000 of this week's 5,000 weekly credits are left, and 0 are "
            "extra credits.",
        allowance: (left: "5,000", usedUp: false, over: null),
        top: [
          "You have 5,000 credits",
          "5,000 of this week's 5,000 weekly credits are left, and 0 are extra "
              "credits.",
        ],
        line: "5,000 of 5,000 credits left · resets ",
      ),
      (
        state: "a week part used",
        why: null,
        spendable: "3,515 credits",
        from:
            "3,515 of this week's 5,000 weekly credits are left, and 0 are "
            "extra credits.",
        allowance: (left: "3,515", usedUp: false, over: null),
        top: [
          "You have 3,515 credits",
          "3,515 of this week's 5,000 weekly credits are left, and 0 are extra "
              "credits.",
        ],
        line: "3,515 of 5,000 credits left · resets ",
      ),
      (
        state: "under a credit left",
        why: null,
        spendable: "under 1 credit",
        from: null,
        allowance: (left: "0", usedUp: true, over: null),
        top: ["You have under 1 credit"],
        line: "Used up · resets ",
      ),
      (
        state: "the subscription credits used up",
        why: usedUp,
        spendable: "0 credits",
        from: null,
        allowance: (left: "0", usedUp: true, over: null),
        top: [usedUp],
        line: "Used up · resets ",
      ),
      (
        state: "owing past them, with extra credits",
        why: null,
        spendable: "7,999 credits",
        from:
            "None of this week's 5,000 weekly credits are left, and 10,000 are "
            "extra credits, less the 2,001 you owe.",
        allowance: (left: "0", usedUp: true, over: "2,001 credits"),
        top: [
          "You have 7,999 credits",
          "None of this week's 5,000 weekly credits are left, and 10,000 are "
              "extra credits, less the 2,001 you owe.",
        ],
        line: "Over by 2,001 credits, paid first from next week's credits · ",
      ),
      (
        state: "no plan",
        why: noPlan,
        spendable: "0 credits",
        from: null,
        allowance: null,
        top: [noPlan],
        line: null,
      ),
    ];

    for (final row in states) {
      test(row.state, () {
        final summary = Summary.of(
          said(why: row.why, spendable: row.spendable, from: row.from),
        );
        expect(switch (summary) {
          SummaryFree() => throw StateError("Not on the free tier"),
          SummaryOut(:final why) => [why],
          SummaryLeft(:final left, :final from) => [left, ?from],
        }, row.top);
        final allowance = row.allowance;
        if (allowance == null) {
          expect(row.line, isNull);
          return;
        }
        final shown = AllowanceView(
          size: "5,000",
          left: allowance.left,
          percentUsed: allowance.usedUp ? 100 : 0,
          usedUp: allowance.usedUp,
          over: allowance.over,
          resetsAt: resets,
        );
        expect(
          allowanceLine(shown, now: now),
          "${row.line}Nov 16, 9:00\u202fAM",
        );
      });
    }
  });

  group("the free tier's day, on the credit line and the credit page", () {
    // 4:00 PM in the local zone, as the device writes it.
    final at = DateTime(2026, 11, 15, 16).millisecondsSinceEpoch;
    const time = "4:00\u202fPM";
    const dayLeft =
        "62 of 100 free credits left today. They go back to 100 at ";
    const daySpent =
        "You have used your free credits for now. 100 more arrive at ";
    const signIn = "Your free credits were paused while you were away.";
    const waits =
        "Today's trials are all taken. Yours, 2,500 credits, arrives on a "
        "later day. There is nothing more to do.";

    // The core's words for each day, as its tests have them, and what the
    // credit line and the page's first lines say. The web's
    // `summary.test.ts` has the same rows.
    final days = [
      (
        state: "the day's credits left",
        why: null,
        free: freeView(
          "62 free credits left today",
          lead: TimedWords(before: dayLeft, at: at, after: "."),
        ),
        line: "62 free credits left today",
        top: ["$dayLeft$time."],
      ),
      (
        state: "the day's credits spent",
        why: WhyOut.daySpent,
        free: freeView(
          "0 free credits left today",
          lead: TimedWords(
            before: daySpent,
            at: at,
            after: ", or start the plan to go on.",
          ),
        ),
        line: "0 free credits left today",
        top: ["$daySpent$time, or start the plan to go on."],
      ),
      (
        state: "paused for a sign-in",
        why: WhyOut.signIn,
        free: freeView(
          "Free",
          lead: const TimedWords(before: signIn, after: ""),
        ),
        line: "Free",
        top: [signIn],
      ),
      (
        state: "paused for a reason the core doesn't know",
        why: WhyOut.unknown,
        free: freeView("Free"),
        line: "Free",
        top: ["Out: unknown."],
      ),
      (
        state: "a trial that waits for a later day",
        why: null,
        free: freeView(
          "62 free credits left today",
          lead: TimedWords(before: dayLeft, at: at, after: "."),
          trial: waits,
        ),
        line: "62 free credits left today",
        top: ["$dayLeft$time.", waits],
      ),
      (
        state: "a balance, the day's credits spent",
        why: null,
        free: freeView(
          "2,400 credits",
          lead: TimedWords(
            before: "0 of 100 free credits left today. They go back to 100 at ",
            at: at,
            after: ".",
          ),
          balance: "Your cloud computer runs on them.",
        ),
        line: "2,400 credits",
        top: [
          "0 of 100 free credits left today. They go back to 100 at $time.",
        ],
      ),
    ];

    for (final row in days) {
      test(row.state, () {
        final credits = creditsView(row.why, free: row.free);
        expect(creditLine(credits), row.line);
        expect(switch (Summary.of(credits)) {
          SummaryFree(:final lead, :final trial) => [?lead, ?trial],
          _ => throw StateError("Not the free tier's"),
        }, row.top);
      });
    }
  });

  group("the Plan panel's view", () {
    test("offers the plan without one, or once it broke", () {
      PlanKind kind(PlanView? plan) => planKind(creditsView(null, plan: plan));
      expect(kind(null), PlanKind.none);
      expect(kind(planView(BrokenPlanStanding(on_: dec4))), PlanKind.none);
      expect(kind(activePlan(dec4)), PlanKind.subscribed);
      expect(kind(duePlan(nov14)), PlanKind.subscribed);
      expect(kind(endedPlan(dec4)), PlanKind.ended);
      expect(kind(planView(const UnknownPlanStanding())), PlanKind.unknown);
      expect(unknownPlan, "Update lexe.bot to see the plan.");
    });
  });

  group("the plan on offer", () {
    const includes = [
      "Your own cloud computer, storage included",
      "5,000 credits each week. We use these credits before your "
          "extra credits. Unused weekly credits don't roll over.",
    ];

    List<Object?> parts(OfferView offer) {
      final (:price, :covers, :after, :includes) = planOffer(offer);
      return [price, covers, after, includes];
    }

    test("costs a month", () {
      expect(parts(offerView), [
        r"$25",
        "a month",
        "Cancel any time.",
        includes,
      ]);
    });

    test("says a first payment's months free with the price", () {
      expect(parts(offerWith(planFreeMonths: 1)), [
        r"$25",
        "for your first two months",
        r"Then $25 a month. Cancel any time.",
        includes,
      ]);
      expect(
        planOffer(offerWith(planFreeMonths: 2)).covers,
        "for your first 3 months",
      );
    });

    test("is its price a month alone where the app takes no payment", () {
      onIos(() {
        expect(parts(offerWith(planFreeMonths: 1)), [
          r"$25",
          "a month",
          null,
          includes,
        ]);
      });
    });

    test("says when the last plan ended, and its computer's deletion", () {
      final broken = creditsView(
        null,
        plan: planView(BrokenPlanStanding(on_: noon(10, 1))),
      );
      final gone = cloudHome(
        NoComputerHomeState(
          deletedAt: noon(11, 10),
          next: NextComputer.withPlan,
        ),
      );
      expect(
        lastPlanLine(broken, [gone], now: now),
        "Your last plan ended on ${kept("Oct 1")}, and Cloud's computer was "
        "deleted on ${kept("Nov 10")}. Your chats are kept.",
      );
      // Not deleted yet, or under the new chat's page's own words.
      final asleep = cloudHome(const AsleepHomeState());
      expect(
        lastPlanLine(broken, [asleep], now: now),
        "Your last plan ended on ${kept("Oct 1")}.",
      );
      expect(
        lastPlanLine(broken, [gone], full: false, now: now),
        "Your last plan ended on ${kept("Oct 1")}.",
      );
      expect(lastPlanLine(creditsView(null), [gone], now: now), isNull);
    });
  });

  group("an ended plan", () {
    final comeback = ComebackView(
      months: 1,
      price: r"$25",
      paidUntil: noon(12, 14),
      breaksAt: noon(12, 20),
    );

    test("says it ended as renewal was off, and when its computer goes", () {
      final ended = EndedPlanStanding(
        on_: noon(11, 4),
        free: false,
        comeback: comeback,
      );
      expect(endedWords(ended, now: now), (
        headline: "Your plan ended on ${kept("Nov 4")}",
        why: "You turned off renewal.",
        deleted:
            "Cloud's computer and files will be deleted on or after "
            "${kept("Dec 20")}, which can't be undone. Your chats won't be "
            "deleted.",
      ));
    });

    test("says a free plan ran out, not that renewal was off", () {
      final free = EndedPlanStanding(
        on_: noon(11, 4),
        free: true,
        comeback: comeback,
      );
      final words = endedWords(free, now: now);
      expect(
        (words.headline, words.why),
        ("Your free plan ended on ${kept("Nov 4")}", null),
      );
    });

    test("says what restarting it pays for: a month from today", () {
      expect(
        restartHint(comeback, offerView, now: now),
        "\$25 pays for the plan from today until ${kept("Dec 14")}.",
      );
      final free = offerWith(planFreeMonths: 1);
      expect(
        restartHint(comeback, free, now: now),
        "\$25 pays for the plan from today until ${kept("Dec 14")}. You get "
        "your first two months for the price of one.",
      );
      // Where the app takes no payment, no months free.
      expect(
        onIos(() => restartHint(comeback, free, now: now)),
        "\$25 pays for the plan from today until ${kept("Dec 14")}.",
      );
    });
  });

  group("where a plan stands", () {
    /// The account with `plan`, its methods the Visa and an Alby Hub,
    /// picked for both, but as the rest says.
    CreditsView credits(
      PlanView? plan, {
      List<WalletView>? wallets,
      PayWith? planWith = const WalletPayWith(id: 1),
    }) => creditsView(
      null,
      plan: plan,
      card: visa,
      wallets: wallets ?? [walletView(1)],
      planWith: planWith,
      topUpWith: const WalletPayWith(id: 1),
    );

    test("renews by what can pay it, or ends", () {
      expect(
        headline(credits(activePlan(dec4)), now: now),
        "Renews on ${kept("Dec 4")}",
      );
      final off = credits(activePlan(dec4, renews: false));
      expect(headline(off, now: now), "Ends on ${kept("Dec 4")}");
    });

    test("is paid, or free, until its end, with nothing to renew it", () {
      final none = credits(activePlan(dec4), planWith: null);
      expect(headline(none, now: now), "Paid until ${kept("Dec 4")}");
      final revoked = credits(
        activePlan(dec4),
        wallets: [walletView(1, pays: false)],
      );
      expect(headline(revoked, now: now), "Paid until ${kept("Dec 4")}");
      final free = credits(
        activePlan(dec4, free: true, renews: false),
        planWith: null,
      );
      expect(headline(free, now: now), "Free until ${kept("Dec 4")}");
    });

    test("is due since its months ended, or paused since its grace", () {
      final failed = credits(duePlan(nov14, failure: failure()));
      expect(headline(failed, now: now), "Payment due since ${kept("Nov 14")}");
      final paused = credits(
        duePlan(noon(11, 11), paused: true, failure: failure()),
      );
      expect(headline(paused, now: now), "Paused since ${kept("Nov 12")}");
    });

    test("still renews while its first payment is under way", () {
      expect(
        headline(credits(duePlan(nov14)), now: now),
        "Renews on ${kept("Nov 14")}",
      );
    });

    test("says nothing of a plan that isn't subscribed", () {
      expect(headline(credits(null), now: now), "");
      expect(headline(credits(endedPlan(dec4)), now: now), "");
    });

    test("says its terms, and a first payment's months free", () {
      expect(
        termsLine(offerView),
        r"The plan is $25 a month, and includes 5,000 weekly credits.",
      );
      expect(
        termsLine(offerWith(planFreeMonths: 1)),
        r"The plan is $25 a month, and includes 5,000 weekly credits. You get "
        "your first two months for the price of one.",
      );
      expect(
        onIos(() => termsLine(offerWith(planFreeMonths: 1))),
        r"The plan is $25 a month, and includes 5,000 weekly credits.",
      );
    });
  });

  group("a plan that is due", () {
    test("says what failed, why, and when it's tried again", () {
      final card = dueCard(
        dueOf(duePlan(nov14, failure: failure())),
        tried: false,
        now: now,
      )!;
      expect(card.bad, isFalse);
      expect(
        card.heading,
        r"Your $25 payment from Alby Hub didn't go through.",
      );
      expect(card.said, [
        "Reason: Not enough funds in your wallet.",
        "We'll try again today at 2:00\u202fPM.",
      ]);
      expect(
        card.after,
        "Everything stays working until ${kept("Nov 15")}, 12:00\u202fPM.",
      );
    });

    test("says a card's failure, with no reason, and no next try", () {
      final silent = failure(wallet: null, why: null, retries: false);
      final card = dueCard(
        dueOf(duePlan(nov14, failure: silent)),
        tried: false,
        now: now,
      )!;
      expect(card.heading, r"Your $25 card payment didn't go through.");
      expect(card.said, ["We've stopped trying by ourselves."]);
    });

    test("says a retry failed just now, and what it tried to charge", () {
      final owed = failure(price: r"$50");
      final card = dueCard(
        dueOf(duePlan(nov14, failure: owed, price: r"$50")),
        tried: true,
        now: now,
      )!;
      expect(
        card.heading,
        r"Your $50 payment from Alby Hub didn't go through.",
      );
      expect(card.said.last, "We tried just now.");
    });

    test("says nothing while its first payment is under way", () {
      expect(dueCard(dueOf(duePlan(nov14)), tried: false, now: now), isNull);
    });

    test("says when a paused plan's computer goes, failed or not", () {
      final paused = dueOf(duePlan(noon(11, 11), paused: true));
      final card = dueCard(paused, tried: false, now: now)!;
      expect(card.bad, isTrue);
      expect(card.heading, r"Your $25 payment hasn't gone through.");
      expect(card.said, isEmpty);
      expect(
        card.after,
        "Your agent can't run until the plan is paid. Pay by "
        "${kept("Dec 26")}, or Cloud's computer and files will be deleted, "
        "which can't be undone. Your chats won't be deleted.",
      );
    });

    test("doesn't ask to pay where the app takes no payment", () {
      final paused = dueOf(duePlan(noon(11, 11), paused: true));
      final card = onIos(() => dueCard(paused, tried: false, now: now))!;
      expect(
        card.after,
        "Your agent can't run until the plan is paid. If the plan isn't paid "
        "by ${kept("Dec 26")}, Cloud's computer and files will be deleted, "
        "which can't be undone. Your chats won't be deleted.",
      );
      // What failed, and when it's tried again, are facts there too.
      final failed = dueOf(duePlan(nov14, failure: failure()));
      final warned = onIos(() => dueCard(failed, tried: false, now: now))!;
      expect(warned.said, [
        "Reason: Not enough funds in your wallet.",
        "We'll try again today at 2:00\u202fPM.",
      ]);
    });

    test("tries again today, tomorrow, or on a later day", () {
      int at(int day, int hour) => secs(DateTime(2026, 11, day, hour));
      final local = DateTime(2026, 11, 14, 9);
      expect(retryWhen(at(14, 15), now: local), "today at 3:00\u202fPM");
      expect(retryWhen(at(15, 9), now: local), "tomorrow at 9:00\u202fAM");
      expect(
        retryWhen(at(17, 9), now: local),
        "on ${kept("Nov 17")} at 9:00\u202fAM",
      );
    });
  });

  group("the plan's payment method", () {
    CreditsView credits(
      PlanView plan, {
      List<WalletView>? wallets,
      PayWith? planWith = const WalletPayWith(id: 1),
    }) => creditsView(
      null,
      plan: plan,
      card: visa,
      wallets: wallets ?? [walletView(1)],
      planWith: planWith,
      topUpWith: const WalletPayWith(id: 1),
    );

    test("pays what is due now, if anything is", () {
      final due = credits(duePlan(nov14, failure: failure()));
      expect(
        methodHint(due, now: now),
        "The payment method you pick pays what is due now, and the months "
        "after.",
      );
    });

    test("charges nothing now, and pays at the plan's end", () {
      expect(
        methodHint(credits(activePlan(dec4)), now: now),
        "Nothing is charged now. The payment method you pick pays \$25 on "
        "${kept("Dec 4")}.",
      );
    });

    test(
      "leaves renewal off, once a method was picked, able to pay or not",
      () {
        final off = activePlan(dec4, renews: false);
        const says = "Nothing is charged now, and renewal stays off.";
        expect(methodHint(credits(off), now: now), says);
        final revoked = credits(off, wallets: [walletView(1, pays: false)]);
        expect(methodHint(revoked, now: now), says);
        // The first one picked turns it on.
        expect(
          methodHint(credits(off, planWith: null), now: now),
          startsWith(
            "Nothing is charged now. The payment method you pick pays",
          ),
        );
      },
    );

    test("turns a free plan's renewal on, whatever was picked", () {
      final free = activePlan(dec4, renews: false, free: true);
      expect(
        methodHint(credits(free), now: now),
        "Nothing is charged now. The payment method you pick pays \$25 on "
        "${kept("Dec 4")}.",
      );
    });
  });

  group("the plan's renewal", () {
    CreditsView credits(PlanView plan, {PayWith? planWith}) => creditsView(
      null,
      plan: plan,
      card: visa,
      wallets: [walletView(1)],
      planWith: planWith,
      topUpWith: const WalletPayWith(id: 1),
    );
    CreditsView byAlby(PlanView plan) =>
        credits(plan, planWith: const WalletPayWith(id: 1));

    test("says what pays, and when", () {
      expect(
        renewalLine(byAlby(activePlan(dec4)), now: now),
        "Alby Hub pays \$25 on ${kept("Dec 4")}.",
      );
    });

    test("asks for a method while none can pay", () {
      expect(
        renewalLine(credits(activePlan(dec4)), now: now),
        "Choose a payment method to keep the plan after ${kept("Dec 4")}.",
      );
    });

    test("says when the plan ends, and its computer goes, while off", () {
      final off = activePlan(dec4, renews: false, breaksAt: noon(1, 18, 2027));
      expect(
        renewalLine(byAlby(off), now: now),
        "The plan ends on ${kept("Dec 4")}. Cloud's computer and files are "
        "kept until ${kept("Jan 18, 2027")}. Your chats won't be deleted.",
      );
      // An older server doesn't say when the computer goes.
      final unsaid = activePlan(dec4, renews: false);
      expect(
        renewalLine(byAlby(unsaid), now: now),
        "The plan ends on ${kept("Dec 4")}. Your chats won't be deleted.",
      );
    });

    test("says who is paying what is due, until a try fails", () {
      final paying = byAlby(duePlan(nov14));
      expect(renewalLine(paying, now: now), r"Alby Hub is paying $25.");
      final failed = byAlby(duePlan(nov14, failure: failure()));
      expect(renewalLine(failed, now: now), isNull);
      final paused = byAlby(duePlan(nov14, paused: true));
      expect(renewalLine(paused, now: now), isNull);
    });

    test("shows its switch where the app takes payment", () {
      for (final plan in [
        activePlan(dec4),
        activePlan(dec4, renews: false),
        duePlan(nov14),
      ]) {
        expect(renewalEnds(byAlby(plan), now: now), isNull);
        expect(renewalEnds(credits(plan), now: now), isNull);
      }
    });

    test("says the day it ends in its switch's place, off where the app "
        "takes no payment, and asks for no method", () {
      onIos(() {
        // On, it shows its switch, which turns it off.
        final on = byAlby(activePlan(dec4));
        expect(renewalEnds(on, now: now), isNull);
        expect(
          renewalLine(on, now: now),
          "Alby Hub pays \$25 on ${kept("Dec 4")}.",
        );
        // Off, nothing here turns it on.
        final off = byAlby(
          activePlan(dec4, renews: false, breaksAt: noon(1, 18, 2027)),
        );
        expect(renewalEnds(off, now: now), "Ends on ${kept("Dec 4")}");
        expect(
          renewalLine(off, now: now),
          "Cloud's computer and files are kept until ${kept("Jan 18, 2027")}. "
          "Your "
          "chats "
          "won't "
          "be "
          "deleted.",
        );
        final unsaid = byAlby(activePlan(dec4, renews: false));
        expect(renewalLine(unsaid, now: now), "Your chats won't be deleted.");
        // Nothing can pay: no method is asked for.
        final none = credits(activePlan(dec4));
        expect(renewalEnds(none, now: now), "Ends on ${kept("Dec 4")}");
        expect(renewalLine(none, now: now), isNull);
        // Due, with nothing to pay it, it has no day to end on.
        expect(renewalEnds(credits(duePlan(nov14)), now: now), isNull);
        expect(renewalEnds(byAlby(duePlan(nov14)), now: now), isNull);
      });
    });
  });

  group("the end of a free plan", () {
    /// Noon on `day` of `month` of 2026, in the local zone.
    DateTime at(int month, int day) => DateTime(2026, month, day, 12);
    final free = activePlan(dec4, free: true, renews: false);
    final comped = creditsView(null, plan: free);
    const ends =
        "Your free plan ends Dec 4. Add a payment method to keep the plan.";

    /// The account with `plan`, its Alby Hub picked for it, `pays` or not.
    CreditsView picked(PlanView plan, {bool pays = true}) => creditsView(
      null,
      plan: plan,
      wallets: [walletView(1, pays: pays)],
      planWith: const WalletPayWith(id: 1),
    );

    test("says so in its last 7 days, and on the last that it is today", () {
      expect(freeTimeEnding(comped, now: at(11, 26)), isNull);
      expect(freeTimeEnding(comped, now: at(11, 27)), ends);
      expect(freeTimeEnding(comped, now: at(12, 3)), ends);
      expect(
        freeTimeEnding(comped, now: at(12, 4)),
        "Your free plan ends today. Add a payment method to keep the plan.",
      );
      // The plan is over.
      expect(freeTimeEnding(comped, now: at(12, 5)), isNull);

      // Counted across a month and a year, dated as `formatDay` dates it.
      final jan3 = creditsView(
        null,
        plan: activePlan(noon(1, 3, 2027), free: true),
      );
      expect(freeTimeEnding(jan3, now: at(12, 26)), isNull);
      expect(
        freeTimeEnding(jan3, now: at(12, 27)),
        "Your free plan ends Jan 3, 2027. Add a payment method to keep the "
        "plan.",
      );
    });

    test("says nothing of a plan something would renew", () {
      final day = at(12, 3);
      expect(freeTimeEnding(picked(activePlan(dec4)), now: day), isNull);
      // A method picked for it, and the switch on.
      final renewed = picked(activePlan(dec4, free: true));
      expect(freeTimeEnding(renewed, now: day), isNull);
      // Picked, but off, or unable to pay: nothing renews it.
      expect(freeTimeEnding(picked(free), now: day), ends);
      final unable = picked(activePlan(dec4, free: true), pays: false);
      expect(freeTimeEnding(unable, now: day), ends);
      expect(freeTimeEnding(null, now: day), isNull);
    });

    test("says it by a new chat's greeting in place of saying it is free", () {
      expect(
        freeTimeLine(comped, 0, now: at(11, 26)),
        "lexe.bot is free for you until Dec 4.",
      );
      expect(freeTimeLine(comped, 0, now: at(12, 3)), ends);
      expect(freeTimeLine(comped, 1, now: at(12, 3)), isNull);
      final paid = creditsView(null, plan: activePlan(dec4));
      expect(freeTimeLine(paid, 0, now: at(11, 26)), isNull);
      expect(freeTimeLine(null, 0, now: at(11, 26)), isNull);
    });

    test("says when it ends alone where the app takes no payment", () {
      onIos(() {
        expect(
          freeTimeEnding(comped, now: at(12, 3)),
          "Your free plan ends Dec 4.",
        );
        expect(
          freeTimeEnding(comped, now: at(12, 4)),
          "Your free plan ends today.",
        );
        expect(
          freeTimeLine(comped, 0, now: at(12, 3)),
          "Your free plan ends Dec 4.",
        );
      });
    });
  });

  group("this week's subscription credits", () {
    final allowance = AllowanceView(
      size: "5,000",
      left: "3,000",
      percentUsed: 40,
      usedUp: false,
      resetsAt: secs(DateTime(2026, 11, 20, 17)),
    );
    final local = DateTime(2026, 11, 14);

    test("says what is left, or that they're used up, and when they reset", () {
      expect(
        allowanceLine(allowance, now: local),
        "3,000 of 5,000 credits left · resets Nov 20, 5:00\u202fPM",
      );
      final used = AllowanceView(
        size: allowance.size,
        left: "0",
        percentUsed: 100,
        usedUp: true,
        resetsAt: allowance.resetsAt,
      );
      expect(
        allowanceLine(used, now: local),
        "Used up · resets Nov 20, 5:00\u202fPM",
      );
    });

    test("says what is owed past them, paid from next week's", () {
      final over = AllowanceView(
        size: allowance.size,
        left: "0",
        percentUsed: 100,
        usedUp: true,
        over: "1,234 credits",
        resetsAt: allowance.resetsAt,
      );
      expect(
        allowanceLine(over, now: local),
        "Over by 1,234 credits, paid first from next week's credits · Nov 20, "
        "5:00\u202fPM",
      );
    });
  });

  group("the methods", () {
    /// The account with `plan`, an Alby Hub for the plan, a Coinos for
    /// extra credits, and the Visa, but as the rest says.
    CreditsView credits({
      PlanView? plan,
      bool noPlan = false,
      List<WalletView>? wallets,
      bool card = true,
      PayWith? planWith = const WalletPayWith(id: 1),
      PayWith? topUpWith = const WalletPayWith(id: 2),
      bool addCard = false,
      bool connectWallet = true,
      bool invoice = false,
    }) => creditsView(
      null,
      plan: noPlan ? null : (plan ?? activePlan(dec4)),
      card: card ? visa : null,
      wallets: wallets ?? [walletView(1), walletView(2, name: "Coinos")],
      planWith: planWith,
      topUpWith: topUpWith,
      addCard: addCard,
      connectWallet: connectWallet,
      invoice: invoice,
    );

    test("lists the wallets, oldest first, then the card", () {
      expect(methodsOf(credits()).map((m) => [m.key, m.name, m.by]), [
        ["wallet:1", "Alby Hub", const WalletPayWith(id: 1)],
        ["wallet:2", "Coinos", const WalletPayWith(id: 2)],
        ["card", "Visa ending in 4242", const CardPayWith()],
      ]);
      expect(methodsOf(credits(noPlan: true, card: false, wallets: [])), []);
    });

    test("names each by the key of what pays", () {
      expect(keyOf(const CardPayWith()), "card");
      expect(keyOf(const WalletPayWith(id: 3)), "wallet:3");
      expect(keyOf(const InvoicePayWith()), "invoice");
    });

    test("says what each pays for", () {
      final [alby, coinos, card] = methodsOf(credits());
      expect(uses(credits(), alby), ["Plan"]);
      expect(uses(credits(), coinos), ["Extra credits"]);
      expect(uses(credits(), card), isEmpty);
      final both = credits(
        noPlan: true,
        planWith: const CardPayWith(),
        topUpWith: const CardPayWith(),
      );
      expect(uses(both, card), ["Plan", "Extra credits"]);
    });

    test("finds the plan's, while it can pay", () {
      expect(planPayer(credits())?.name, "Alby Hub");
      expect(
        methodOf(credits(), const CardPayWith())?.name,
        "Visa ending in 4242",
      );
      // Gone, or unable to pay.
      expect(methodOf(credits(), const WalletPayWith(id: 9)), isNull);
      expect(methodOf(credits(), null), isNull);
      final revoked = credits(
        wallets: [
          walletView(1, pays: false, standing: const ExpiredWalletStanding()),
        ],
      );
      expect(planPayer(revoked), isNull);
    });

    test("renews while its switch is on, or it's due, and its method can "
        "pay", () {
      expect(renews(credits()), isTrue);
      expect(renews(credits(plan: activePlan(dec4, renews: false))), isFalse);
      expect(renews(credits(plan: duePlan(dec4))), isTrue);
      expect(renews(credits(planWith: null)), isFalse);
      expect(renews(credits(noPlan: true)), isFalse);
    });

    test("says why a wallet can't pay, short", () {
      String? off(WalletStanding standing) =>
          cantPay(walletView(1, pays: false, standing: standing));
      expect(
        off(const RevokedWalletStanding(why: "Gone")),
        "The connection was revoked",
      );
      expect(off(const ExpiredWalletStanding()), "The connection has ended");
      expect(
        off(const ReadOnlyWalletStanding()),
        "Read only: staging can't charge a Lexe wallet",
      );
      // A standing this version doesn't know says nothing.
      expect(off(const UnknownWalletStanding()), isNull);
      expect(cantPay(walletView(1)), isNull);
    });

    test("says none yet, and when one may be added", () {
      String none(PlanView? plan) =>
          noMethodsLine(credits(plan: plan, noPlan: plan == null));
      expect(none(activePlan(dec4)), "None yet.");
      expect(none(duePlan(dec4)), "None yet.");
      expect(
        none(null),
        "None yet. You can add a payment method now, or when you start the "
        "plan.",
      );
      expect(
        none(planView(BrokenPlanStanding(on_: dec4))),
        "None yet. You can add a payment method now, or when you start the "
        "plan.",
      );
      expect(
        none(endedPlan(dec4)),
        "None yet. You can add a payment method now, or when you restart the "
        "plan.",
      );
      // Where the app takes no payment, only that there is none.
      onIos(() {
        for (final plan in [null, endedPlan(dec4), activePlan(dec4)]) {
          expect(none(plan), "None yet.");
        }
      });
    });

    test("asks before disconnecting, saying if the plan then ends", () {
      final [alby, coinos, _] = methodsOf(credits());
      expect(disconnectConfirm(credits(), alby, now: now), (
        title: "Disconnect Alby Hub?",
        body:
            "The plan renews with Alby Hub, so disconnecting ends the plan on "
            "${kept("Dec 4")} unless you choose another payment method. Revoke "
            "the connection in your wallet too.",
      ));
      expect(disconnectConfirm(credits(), coinos, now: now), (
        title: "Disconnect Coinos?",
        body: "Revoke the connection in your wallet too.",
      ));
      // Where the app takes no payment, it asks for no other.
      expect(
        onIos(() => disconnectConfirm(credits(), alby, now: now).body),
        "The plan renews with Alby Hub, so disconnecting ends the plan on "
        "${kept("Dec 4")}. "
        "Revoke the connection in your wallet too.",
      );
      // Its months are over, so the plan ends at once.
      final due = credits(plan: duePlan(dec4));
      expect(
        disconnectConfirm(due, alby, now: now).body,
        startsWith(
          "The plan renews with Alby Hub, so disconnecting ends the plan at "
          "once unless",
        ),
      );
      // Renewal off: nothing ends that wouldn't.
      final off = credits(plan: activePlan(dec4, renews: false));
      expect(
        disconnectConfirm(off, alby, now: now).body,
        "Revoke the connection in your wallet too.",
      );
    });

    test("finds the row of what a payment pays with", () {
      final coinos = payment(wallet: "Coinos");
      expect(paymentKey(credits(), coinos), "wallet:2");
      expect(paymentKey(credits(), payment(wallet: "Zeus")), isNull);
      expect(paymentKey(credits(), payment()), isNull);
      final card = payment(method: PayMethod.card);
      expect(paymentKey(credits(), card), "card");
      expect(paymentKey(credits(card: false), card), "new_card");
      final invoice = payment(method: PayMethod.invoice);
      expect(paymentKey(credits(), invoice), "invoice");
    });
  });

  group("a chooser", () {
    CreditsView credits({
      bool plan = true,
      bool card = true,
      List<WalletView>? wallets,
      bool addCard = false,
      bool connectWallet = true,
      bool invoice = false,
    }) => creditsView(
      null,
      plan: plan ? activePlan(dec4) : null,
      card: card ? visa : null,
      wallets: wallets ?? [walletView(1), walletView(2, name: "Coinos")],
      planWith: const WalletPayWith(id: 1),
      topUpWith: const WalletPayWith(id: 2),
      addCard: addCard,
      connectWallet: connectWallet,
      invoice: invoice,
    );

    test("lists the methods, then a wallet to connect", () {
      expect(chooserRows(credits()), [
        (
          key: "wallet:1",
          icon: RowIcon.wallet,
          name: "Alby Hub",
          line: "Bitcoin wallet",
          off: false,
        ),
        (
          key: "wallet:2",
          icon: RowIcon.wallet,
          name: "Coinos",
          line: "Bitcoin wallet",
          off: false,
        ),
        (
          key: "card",
          icon: RowIcon.card,
          name: "Visa ending in 4242",
          line: "Card, through Stripe",
          off: false,
        ),
        (
          key: "connect",
          icon: RowIcon.wallet,
          name: "Connect a wallet",
          line: "Lexe, Alby Go, Zeus and others",
          off: false,
        ),
      ]);
    });

    test("offers a card to add while none is saved, and an invoice", () {
      final rows = chooserRows(
        credits(plan: false, card: false, addCard: true, invoice: true),
        invoice: true,
      );
      expect(rows, [
        (
          key: "wallet:1",
          icon: RowIcon.wallet,
          name: "Alby Hub",
          line: "Bitcoin wallet",
          off: false,
        ),
        (
          key: "wallet:2",
          icon: RowIcon.wallet,
          name: "Coinos",
          line: "Bitcoin wallet",
          off: false,
        ),
        (
          key: "new_card",
          icon: RowIcon.card,
          name: "Add a card",
          line: "On Stripe's page",
          off: false,
        ),
        (
          key: "connect",
          icon: RowIcon.wallet,
          name: "Connect a wallet",
          line: "Lexe, Alby Go, Zeus and others",
          off: false,
        ),
        (
          key: "invoice",
          icon: RowIcon.zap,
          name: "Pay an invoice",
          line: "Once, from any Lightning wallet",
          off: false,
        ),
      ]);
      // Only what the chooser asks for, as the offer takes it.
      final can = credits(
        plan: false,
        card: false,
        addCard: true,
        invoice: true,
      );
      expect(chooserRows(can).last.key, "connect");
      final none = credits(
        plan: false,
        card: false,
        addCard: true,
        connectWallet: false,
      );
      expect(chooserRows(none, invoice: true).last.key, "new_card");
    });

    test("lists only what may be added, for adding one", () {
      final keys = chooserRows(
        credits(plan: false, card: false, addCard: true),
        onlyNew: true,
      ).map((row) => row.key);
      expect(keys, ["new_card", "connect"]);
      final off = credits(plan: false, connectWallet: false);
      expect(chooserRows(off, onlyNew: true), isEmpty);
    });

    test("says why a wallet can't pay in its line, and can't pick it", () {
      final expired = credits(
        plan: false,
        wallets: [
          walletView(1, pays: false, standing: const ExpiredWalletStanding()),
        ],
      );
      final row = chooserRows(expired).first;
      expect((row.line, row.off), ("The connection has ended", true));
    });

    test("starts on the method picked for its purpose, else the first", () {
      final rows = chooserRows(credits());
      expect(firstRow(rows, const WalletPayWith(id: 2)), "wallet:2");
      expect(firstRow(rows, null), "wallet:1");
      // One that can't pay isn't picked.
      final expired = credits(
        plan: false,
        wallets: [walletView(1, pays: false), walletView(2)],
      );
      final off = chooserRows(expired);
      expect(firstRow(off, const WalletPayWith(id: 1)), "wallet:2");
      expect(firstRow(const [], null), isNull);
    });

    test("chooses what its row names, and pays with it", () {
      final view = credits();
      expect(payWith(choiceOf(view, "wallet:1")!), const WalletPayWith(id: 1));
      expect(payWith(choiceOf(view, "card")!), const CardPayWith());
      expect(choiceOf(view, "new_card"), isA<NewCardChoice>());
      expect(choiceOf(view, "invoice"), isA<InvoiceChoice>());
      expect(payWith(const NewCardChoice()), const CardPayWith());
      expect(payWith(const InvoiceChoice()), const InvoicePayWith());
      expect(choiceOf(view, "connect"), isNull);
      expect(choiceOf(view, "wallet:9"), isNull);
    });

    test("pays on Stripe's page by the card, saved or not", () {
      final view = credits();
      expect(paysOnStripe(choiceOf(view, "card")!), isTrue);
      expect(paysOnStripe(const NewCardChoice()), isTrue);
      expect(paysOnStripe(choiceOf(view, "wallet:1")!), isFalse);
      expect(paysOnStripe(const InvoiceChoice()), isFalse);
    });

    test("names its button by what pays, and how", () {
      final view = credits();
      final alby = choiceOf(view, "wallet:1")!;
      final card = choiceOf(view, "card")!;
      const Choice newCard = NewCardChoice();
      expect(payLabel(alby, r"$25"), r"Pay $25 with Alby Hub");
      expect(payLabel(card, r"$25"), "Continue to Stripe");
      expect(payLabel(newCard, r"$25"), "Continue to Stripe");
      expect(useLabel(alby), "Use Alby Hub");
      expect(useLabel(card), "Use Visa ending in 4242");
      expect(useLabel(newCard), "Continue to Stripe");
      expect(extraLabel(alby, r"$25"), r"Pay $25 with Alby Hub");
      expect(extraLabel(alby, null), "Pay with Alby Hub");
      expect(extraLabel(card, r"$25"), "Continue to Stripe");
      expect(extraLabel(newCard, r"$25"), "Continue to Stripe");
      expect(extraLabel(const InvoiceChoice(), r"$25"), "Show the invoice");
    });
  });

  group("extra credits' amount", () {
    test("reads dollars as typed, in cents", () {
      final cases = {
        "25": 2500,
        " 25.5 ": 2550,
        "25.50": 2550,
        "19.99": 1999,
        "0.05": 5,
        "999999999999": 99999999999900,
        "": null,
        "abc": null,
        "25.": null,
        ".5": null,
        "1.234": null,
        "-5": null,
        "1e3": null,
        "2,500": null,
        r"$25": null,
        // Its cents would overflow `int` and wrap to 584.
        "184467440737095522": null,
      };
      for (final MapEntry(key: typed, value: cents) in cases.entries) {
        expect(centsOf(typed), cents, reason: typed);
      }
    });

    test("starts at the amount the offer suggests", () {
      String start(int cents) =>
          startingDollars(offerWith(topUpDefaultCents: cents));
      expect([2500, 2550, 5].map(start), ["25", "25.50", "0.05"]);
    });

    test("allows only the offer's range", () {
      final cents = [999, 1000, 100000, 100001, null];
      expect(cents.map((c) => allowed(c, offerView)), [
        false,
        true,
        true,
        false,
        false,
      ]);
    });
  });

  group("extra credits", () {
    CreditsView view(PlanView? plan, [int balanceMicro = 0]) => creditsView(
      plan == null ? WhyOut.noPlan : null,
      plan: plan,
      balanceMicro: balanceMicro,
    );

    test("may be bought while the plan is active, or due within its grace", () {
      expect(extraActive(view(activePlan(dec4))), isTrue);
      expect(extraActive(view(duePlan(dec4))), isTrue);
      expect(extraActive(view(duePlan(dec4, paused: true))), isFalse);
      expect(extraActive(view(endedPlan(dec4))), isFalse);
      expect(extraActive(view(null)), isFalse);
    });

    test("show while they may be bought, or some are left", () {
      expect(showsExtra(view(activePlan(dec4))), isTrue);
      expect(showsExtra(view(null)), isFalse);
      expect(showsExtra(view(null, 1)), isTrue);
    });

    test("say what they are, or that they're kept", () {
      expect(
        extraAbout(view(activePlan(dec4))),
        "Extra credits are used once this week's credits run out, and never "
        "expire.",
      );
      expect(
        extraAbout(view(duePlan(dec4, paused: true))),
        "Extra credits are kept, and work again once the plan is paid.",
      );
      for (final plan in [endedPlan(dec4), null]) {
        expect(
          extraAbout(view(plan, 1)),
          "Extra credits are kept, and work again with a plan.",
        );
      }
    });

    test("are lacking while out of credit with none left", () {
      expect(lacking(creditsView(WhyOut.usedUp, balanceMicro: 0)), isTrue);
      expect(lacking(creditsView(WhyOut.noPlan)), isFalse);
      expect(lacking(creditsView(null, balanceMicro: 0)), isFalse);
    });
  });

  group("a payment's panel", () {
    test("says Stripe opens for a card, or else starts", () {
      expect(startingLine(payment(method: PayMethod.card)), "Opening Stripe…");
      expect(startingLine(null), "Opening Stripe…");
      expect(startingLine(payment()), "Starting…");
      expect(startingLine(payment(method: PayMethod.invoice)), "Starting…");
    });

    test("says the wallet is charged, and how many sats once known", () {
      expect(chargingLines(payment()), ["Charging your wallet…"]);
      expect(chargingLines(payment(sats: 25000)), [
        "Charging your wallet…",
        "25,000 sats",
      ]);
    });

    test("says a charge with no answer may have gone through", () {
      const line =
          "lexe.bot's server didn't respond, so this charge may or may not "
          "have gone through. Checking again never charges twice.";
      expect(unconfirmedLines(cantCheck: false), [line]);
      expect(unconfirmedLines(cantCheck: true), [
        line,
        "This message stays until lexe.bot can check your credit again.",
      ]);
    });

    test("says what an invoice asks for, and the time left on it", () {
      final invoice = payment(method: PayMethod.invoice);
      expect(invoiceAmount(invoice, 25000), r"25,000 sats ($25)");
      expect(
        invoiceAmount(payment(method: PayMethod.invoice, price: null), 1),
        "1 sat",
      );
      final at = secs(DateTime(2026, 11, 15, 12));
      DateTime before(int ms) =>
          DateTime.fromMillisecondsSinceEpoch(at * 1000 - ms);
      expect(timeLeft(at, now: before(600000)), "10:00");
      expect(timeLeft(at, now: before(599500)), "10:00");
      expect(timeLeft(at, now: before(59000)), "0:59");
      expect(timeLeft(at, now: before(-5000)), "0:00");
      expect(timeLeft(at, now: before(605000)), "10:05");
    });

    test("says sats in the user's locale, one or more", () {
      expect(satsWords(41234), "41,234 sats");
      expect(satsWords(1), "1 sat");
    });

    test("says what expired: an invoice, a charge or Stripe's page", () {
      expect(
        expiredLine(payment(method: PayMethod.invoice)),
        "This invoice expired unpaid.",
      );
      expect(expiredLine(payment()), "This charge expired unpaid.");
      expect(
        expiredLine(payment(method: PayMethod.card)),
        "The payment page expired. Nothing was charged.",
      );
    });
  });

  group("what a payment came to", () {
    test("says what was paid for, and until when", () {
      final plan = payment(
        purpose: PaymentPurpose.plan,
        state: PaidPaymentState(paidUntil: dec4),
      );
      expect(paidWords(plan, now: now), "Paid. The plan is paid until Dec 4.");
      final unsaid = payment(
        purpose: PaymentPurpose.plan,
        state: const PaidPaymentState(),
      );
      expect(paidWords(unsaid, now: now), "Paid.");
      final extra = payment(state: const PaidPaymentState());
      expect(paidWords(extra, now: now), "Paid. 25,000 credits were added.");
      final card = payment(
        purpose: PaymentPurpose.card,
        price: null,
        state: const PaidPaymentState(),
      );
      expect(paidWords(card, now: now), "Your payment method is saved.");
      // A card saved for the plan, as an older core says it.
      final saved = payment(
        purpose: PaymentPurpose.plan,
        price: null,
        state: const PaidPaymentState(),
      );
      expect(paidWords(saved, now: now), "Your payment method is saved.");
    });

    test("says what didn't go through, by what, and why", () {
      FailedPaymentState failed(String? why) => FailedPaymentState(
        error: ErrorView(kind: ErrorKind.other, message: why ?? "Failed"),
        why: why,
      );
      List<Object> words(PaymentView payment) {
        final (:heading, :lines) = failureWords(payment);
        return [heading, lines];
      }

      final byWallet = payment(
        purpose: PaymentPurpose.plan,
        wallet: "Alby Hub",
        state: failed("Not enough funds in your wallet."),
      );
      expect(words(byWallet), [
        r"Your $25 payment from Alby Hub didn't go through.",
        ["Reason: Not enough funds in your wallet."],
      ]);
      // The server gave no reason: only that it didn't go through.
      final card = payment(method: PayMethod.card, state: failed(null));
      expect(words(card), [r"Your $25 card payment didn't go through.", []]);
      final saved = payment(
        purpose: PaymentPurpose.card,
        method: PayMethod.card,
        price: null,
        state: failed(null),
      );
      expect(failureWords(saved).heading, "The card wasn't added.");
      final unpriced = payment(
        method: PayMethod.card,
        price: null,
        state: failed(null),
      );
      expect(
        failureWords(unpriced).heading,
        "Your card payment didn't go through.",
      );
      // A wallet whose name isn't known, an invoice, or no price yet.
      final unnamed = payment(
        purpose: PaymentPurpose.plan,
        state: failed(null),
      );
      expect(
        failureWords(unnamed).heading,
        r"Your $25 payment didn't go through.",
      );
      final invoice = payment(method: PayMethod.invoice, state: failed(null));
      expect(
        failureWords(invoice).heading,
        r"Your $25 payment didn't go through.",
      );
      final free = payment(
        price: null,
        wallet: "Alby Hub",
        state: failed(null),
      );
      expect(
        failureWords(free).heading,
        "Your payment from Alby Hub didn't go through.",
      );
    });

    test("says why a wallet or a payment failed, if known", () {
      expect(reason("Gone"), ["Reason: Gone"]);
      expect(reason(""), isEmpty);
      expect(reason(null), isEmpty);
    });
  });

  group("Stripe's page", () {
    test("opens for the card or the portal alone", () {
      final none = creditsView(null);
      final saved = creditsView(null, card: visa);
      const wallet = WalletPayWith(id: 1);
      const card = CardPayWith();
      final cases = <(Intent, CreditsView), bool>{
        (const BuyCreditsIntent(cents: 2500, by: wallet), none): false,
        (const BuyCreditsIntent(cents: 2500, by: InvoicePayWith()), none):
            false,
        (const PayPlanIntent(by: wallet), none): false,
        // A saved card is picked at once.
        (const SetPlanMethodIntent(by: card), saved): false,
        // "Retry now" has no page: the card is charged, or a link shows.
        (const RetryPlanIntent(), saved): false,
        (const PayPlanIntent(by: card), saved): true,
        (const BuyCreditsIntent(cents: 2500, by: card), saved): true,
        (const SetPlanMethodIntent(by: card), none): true,
        (const AddCardIntent(), none): true,
        (const OpenPortalIntent(), saved): true,
        (const SetRenewalIntent(renews: true), saved): false,
      };
      for (final MapEntry(key: (intent, credits), value: opens)
          in cases.entries) {
        expect(opensStripe(intent, credits), opens, reason: "$intent");
      }
    });

    test("links to Stripe's page by what it is for", () {
      const ready = ReadyPaymentState(url: "https://pay", expiresAt: 0);
      expect(stripeLink(null), "Manage on Stripe");
      expect(
        stripeLink(payment(purpose: PaymentPurpose.card, price: null)),
        "Add the card on Stripe",
      );
      for (final purpose in PaymentPurpose.values) {
        expect(
          stripeLink(payment(purpose: purpose, state: ready)),
          "Continue on Stripe",
          reason: "$purpose",
        );
      }
    });

    test("opens a ready page, and checks one coming or open", () {
      const ready = ReadyPaymentState(url: "https://pay", expiresAt: 0);
      final paying = creditsView(null, payment: payment(state: ready));
      expect((stripeUrl(paying), onStripe(paying)), ("https://pay", true));
      final portal = creditsView(
        null,
        portal: const ReadyPortalView(url: "https://p"),
      );
      expect((stripeUrl(portal), onStripe(portal)), ("https://p", true));
      final opening = creditsView(null, portal: const StartingPortalView());
      expect((stripeUrl(opening), onStripe(opening)), (null, true));
      for (final ended in [
        const PaidPaymentState(),
        const ExpiredPaymentState(),
        const FailedPaymentState(
          error: ErrorView(kind: ErrorKind.other, message: "No"),
        ),
      ]) {
        final done = creditsView(null, payment: payment(state: ended));
        expect((stripeUrl(done), onStripe(done)), (null, false));
      }
      final failed = creditsView(
        null,
        portal: const FailedPortalView(
          error: ErrorView(kind: ErrorKind.network, message: "Offline"),
        ),
      );
      expect(onStripe(failed), isFalse);
    });

    test("coming back checks a page on Stripe, or the credit while out of "
        "it with no payment shown", () {
      const ready = ReadyPaymentState(url: "https://pay", expiresAt: 0);
      const unsure = UnconfirmedPaymentState(cantCheck: false);
      final cases = {
        "in credit": (creditsView(null), false),
        "on Stripe": (creditsView(null, payment: payment(state: ready)), true),
        "out of credit": (creditsView(WhyOut.usedUp), true),
        "a charge unconfirmed": (
          creditsView(WhyOut.usedUp, payment: payment(state: unsure)),
          false,
        ),
      };
      for (final MapEntry(key: what, value: (credits, checks))
          in cases.entries) {
        expect(checksOnReturn(credits), checks, reason: what);
      }
    });
  });

  group("on the web", () {
    test("only iOS and the stores' builds take no payment", () {
      addTearDown(() {
        debugDefaultTargetPlatformOverride = null;
        forStore = false;
      });
      for (final platform in TargetPlatform.values) {
        debugDefaultTargetPlatformOverride = platform;
        forStore = false;
        expect(
          takesPayment,
          platform != TargetPlatform.iOS,
          reason: "$platform",
        );
        forStore = true;
        expect(takesPayment, isFalse, reason: "$platform, a store's build");
      }
    });

    test("says what the web sells, or that this app doesn't", () {
      String? line(PaymentPurpose purpose, {required bool linked}) =>
          onWebLine(purpose, offerView, linked: linked);
      expect(
        line(PaymentPurpose.plan, linked: true),
        r"The plan is $25 a month on the web.",
      );
      expect(
        line(PaymentPurpose.card, linked: true),
        r"The plan is $25 a month on the web.",
      );
      expect(
        line(PaymentPurpose.topUp, linked: true),
        "Buy extra credits on the web.",
      );
      expect(
        line(PaymentPurpose.plan, linked: false),
        "The plan can't be bought in this app.",
      );
      expect(
        line(PaymentPurpose.topUp, linked: false),
        "Extra credits can't be bought in this app.",
      );
    });
  });

  group("the wallets to connect", () {
    test("offers the NWC wallets whose flow comes back to the app, in the "
        "picker's order", () {
      expect(offeredWallets.map(nwcName), [
        "Alby Go",
        "Zeus",
        "Primal",
        "Other wallet",
      ]);
      expect(nwcName(NwcWallet.alby), "Alby Hub");
      expect(nwcName(NwcWallet.coinos), "Coinos");
      expect(offeredWallets.map(pasteHint).nonNulls, [
        "In Zeus, open Tools → Nostr Wallet Connect service, create a "
            "connection and copy the connection string.",
        "In Primal, open Settings → Wallet → Connected Apps, create a "
            "connection and copy the connection string.",
        "Create a connection for lexe.bot in your wallet, and paste the "
            "connection string here.",
      ]);
    });

    test("connects a wallet again by its own flow, or else its paste", () {
      WalletView wallet(WalletKind kind, String name) =>
          walletView(1, kind: kind, name: name);
      Object nwc(String name) => againHow(wallet(WalletKind.nwc, name));
      expect(
        againHow(wallet(WalletKind.lexe, "Lexe")),
        const AgainFlow(LexeConnectHow()),
      );
      const albyGo = AgainFlow(NwcConnectHow(wallet: NwcWallet.albyGo));
      expect(nwc("Alby Go"), albyGo);
      // The server numbers a name another wallet has.
      expect(nwc("Alby Go 2"), albyGo);
      expect(againHow(wallet(WalletKind.other, "Alby Go")), albyGo);
      // Its wallet makes a string, or its name is its relay's, or the app
      // doesn't offer its flow, whose page has no way back into it.
      for (final name in ["Zeus", "relay.invalid", "Coinos", "Alby Hub 2"]) {
        expect(nwc(name), isA<AgainPaste>(), reason: name);
      }
    });
  });

  group("a flow that connects a wallet", () {
    const nwcCharges = [
      "lexe.bot can charge this wallet for your plan and any extra credits "
          "you buy",
      "You won't have to approve each payment",
      "Nothing is charged yet",
    ];
    const lexeCharges = [
      "lexe.bot can charge your Lexe wallet for your plan and any extra "
          "credits you buy",
      "You won't have to approve each payment",
      "lexe.bot can't charge more than the monthly budget you approve, fees "
          "included",
      "Nothing is charged yet",
    ];
    const appLink = "nostr+walletauth://wallet.invalid?secret=1";
    const pageLink = "https://wallet.invalid/apps/new?flow=1";
    final nov15 = noon(11, 15);

    FlowPanel? panelOf(
      ConnectBy by,
      ConnectState state, [
      OfferView offer = offerView,
    ]) => flowPanel(ConnectView(by: by, state: state), offer);
    FlowPanel? open(ConnectBy by, String link, [OfferView offer = offerView]) =>
        panelOf(by, OpenConnectState(link: link, expiresAt: nov15), offer);

    test("says it's under way", () {
      const by = LexeConnectBy();
      expect(said(panelOf(by, const StartingConnectState())), [
        "busy",
        "Starting…",
      ]);
      expect(said(panelOf(by, const CompletingConnectState())), [
        "busy",
        "Finishing the connection…",
      ]);
      expect(panelOf(by, const ConnectedConnectState()), isNull);
    });

    test("shows Lexe's link to scan or open in the app", () {
      const link = "https://connect.invalid/lexe/1";
      expect(said(open(const LexeConnectBy(), link)), [
        "open",
        link,
        "Scan with the Lexe app",
        lexeCharges,
        nov15,
        "Continue in Lexe",
        false,
      ]);
    });

    test("says a Lexe wallet connects read only, where the offer does", () {
      final readOnly = offerWith(lexeReadOnly: true);
      final lexe = open(const LexeConnectBy(), appLink, readOnly) as OpenFlow;
      expect(lexe.grants, [
        "lexe.bot can see your Lexe wallet and the wallet's balance",
        "lexe.bot can't charge the wallet on staging",
      ]);
      const albyGo = NwcConnectBy(wallet: NwcWallet.albyGo);
      expect((open(albyGo, appLink, readOnly) as OpenFlow).grants, nwcCharges);
    });

    test("names the wallet whose app approves it", () {
      const albyGo = NwcConnectBy(wallet: NwcWallet.albyGo);
      final flow = open(albyGo, appLink) as OpenFlow;
      expect(
        (flow.ask, flow.open, flow.page, flow.grants),
        ("Scan with Alby Go", "Continue in your wallet", false, nwcCharges),
      );
      for (final by in const [
        NwcConnectBy(wallet: NwcWallet.other),
        NwcConnectBy(),
      ]) {
        expect((open(by, appLink) as OpenFlow).ask, "Scan with your wallet");
      }
    });

    test("opens the page of a wallet that approves on it", () {
      const coinos = NwcConnectBy(wallet: NwcWallet.coinos);
      expect(said(open(coinos, pageLink)), [
        "open",
        pageLink,
        "Approve the connection on Coinos's page",
        nwcCharges,
        nov15,
        "Continue in Coinos",
        true,
      ]);
      final unnamed = open(const NwcConnectBy(), pageLink) as OpenFlow;
      expect(
        (unnamed.ask, unnamed.open),
        (
          "Approve the connection on your wallet's page",
          "Continue in your wallet",
        ),
      );
      // Lexe's link is a page too, which its app opens.
      expect((open(const LexeConnectBy(), pageLink) as OpenFlow).page, isFalse);
    });

    test("says when it expires: how long is left, and the time", () {
      final end = DateTime(2026, 11, 14, 12, 10);
      String at(Duration left, {bool page = false}) => expiryLine(
        OpenFlow(
          link: "",
          ask: "",
          grants: const [],
          expiresAt: secs(end),
          open: "",
          page: page,
        ),
        now: end.subtract(left),
      );
      const time = "(at 12:10\u202fPM)";
      expect(
        at(const Duration(minutes: 10)),
        "QR code expires in 10 minutes $time",
      );
      expect(
        at(const Duration(minutes: 9)),
        "QR code expires in 9 minutes $time",
      );
      expect(
        at(const Duration(minutes: 1)),
        "QR code expires in 1 minute $time",
      );
      expect(
        at(const Duration(seconds: 59, milliseconds: 999)),
        "QR code expires in less than a minute $time",
      );
      // The server says when it has ended, which may be a little later.
      expect(
        at(const Duration(seconds: -5)),
        "QR code expires in less than a minute $time",
      );
      expect(
        at(const Duration(minutes: 9), page: true),
        "This request expires in 9 minutes $time",
      );
    });

    test("withholds a web address that isn't plain, for any wallet", () {
      const line =
          "This connection's link isn't a plain web address, so this app "
          "doesn't open the link.";
      for (final link in const [
        "https://coin.example@evil.example/x",
        r"https://coin.example\@evil.example/x",
        "https://coin.example/x y",
        "https:///x",
      ]) {
        for (final by in const [
          NwcConnectBy(wallet: NwcWallet.coinos),
          LexeConnectBy(),
        ]) {
          expect(said(open(by, link)), ["withheld", line], reason: link);
        }
      }
    });

    test("says why it ended and what to do next, and tries again", () {
      const zeus = NwcConnectBy(wallet: NwcWallet.zeus);
      const another = "Try again, or choose another wallet.";
      // The wallet's words, or the server's, then the next step.
      expect(
        said(panelOf(zeus, const RejectedConnectState(why: "Budget too high"))),
        [
          "ended",
          ["Budget too high", another],
          const AgainFlow(NwcConnectHow(wallet: NwcWallet.zeus)),
        ],
      );
      final silent = panelOf(zeus, const RejectedConnectState()) as EndedFlow;
      expect(silent.lines, ["Couldn't connect the wallet.", another]);
      expect(
        said(panelOf(const LexeConnectBy(), const ExpiredConnectState())),
        [
          "ended",
          [
            "The request timed out before it was approved.",
            "Try again, and approve the connection in your wallet.",
          ],
          const AgainFlow(LexeConnectHow()),
        ],
      );
      const failed = FailedConnectState(
        error: ErrorView(
          kind: ErrorKind.other,
          message: "That isn't a connection string",
        ),
      );
      // A string isn't kept: its paste shows again.
      final pasted = panelOf(const PastedConnectBy(), failed) as EndedFlow;
      expect(pasted.lines, ["That isn't a connection string"]);
      expect(pasted.again, isA<AgainPaste>());
      // Another page's flow, whose wallet this one doesn't know, just closes.
      final unknown = panelOf(const NwcConnectBy(), failed) as EndedFlow;
      expect(unknown.again, isNull);
      // With no way to start it again, no next step.
      final refused =
          panelOf(const NwcConnectBy(), const RejectedConnectState())
              as EndedFlow;
      expect(refused.lines, ["Couldn't connect the wallet."]);
    });
  });

  group("the connected wallet", () {
    WalletView lexe({
      String name = "Lexe",
      WalletKind kind = WalletKind.lexe,
      int? expiresAt,
      WalletStanding standing = const ReadyWalletStanding(),
    }) => walletView(
      1,
      kind: kind,
      name: name,
      expiresAt: expiresAt,
      standing: standing,
    );

    test("says its kind, unless its name does, and when it connected", () {
      expect(walletSummary(lexe(), now: now), "Connected Nov 2");
      expect(
        walletSummary(lexe(name: "My lexe"), now: now),
        "Lexe · Connected Nov 2",
      );
      expect(walletSummary(lexe(name: "LEXE"), now: now), "Connected Nov 2");
      final nwc = lexe(kind: WalletKind.nwc, name: "Alby Hub");
      expect(
        walletSummary(nwc, now: now),
        "Nostr Wallet Connect · Connected Nov 2",
      );
      final named = lexe(kind: WalletKind.nwc, name: "Nostr Wallet Connect");
      expect(walletSummary(named, now: now), "Connected Nov 2");
      expect(
        walletSummary(lexe(kind: WalletKind.other), now: now),
        "Connected Nov 2",
      );
    });

    test("says nothing more while it can be charged", () {
      expect(walletLines(lexe(), now: now), isEmpty);
      final unknown = lexe(standing: const UnknownWalletStanding());
      expect(walletLines(unknown, now: now), isEmpty);
    });

    test("says when its connection ends", () {
      expect(walletLines(lexe(expiresAt: dec4), now: now), [
        "This connection ends on Dec 4.",
      ]);
    });

    test("says a charge for the plan failed, and when it's tried again", () {
      const why = r"The wallet has too little to pay $25";
      final retrying = lexe(
        standing: RetryingWalletStanding(why: why, at: noon(11, 15)),
      );
      expect(walletLines(retrying, now: now), [
        "Couldn't charge the wallet for the plan. Trying again Nov 15, "
            "12:00\u202fPM.",
        "Reason: $why",
      ]);
      final silent = lexe(
        standing: RetryingWalletStanding(why: "", at: noon(11, 15)),
      );
      expect(walletLines(silent, now: now), hasLength(1));
    });

    test("says a revoked connection needs connecting again", () {
      const why = "The connection was revoked in the wallet";
      const revoked =
          "This connection was revoked, so lexe.bot can't charge the wallet. "
          "To pay with the wallet, connect the wallet again.";
      final said = lexe(standing: const RevokedWalletStanding(why: why));
      expect(walletLines(said, now: now), [revoked, "Reason: $why"]);
      final silent = lexe(standing: const RevokedWalletStanding(why: ""));
      expect(walletLines(silent, now: now), [revoked]);
    });

    test("says a Lexe wallet read alone can't be charged", () {
      final readOnly = lexe(standing: const ReadOnlyWalletStanding());
      expect(walletLines(readOnly, now: now), [
        "Read only: staging can't charge a Lexe wallet.",
      ]);
    });

    test("says staging can't charge a Lexe wallet, where the offer does", () {
      expect(connectHint(creditsView(null)), isNull);
      final readOnly = creditsView(null, offer: offerWith(lexeReadOnly: true));
      expect(
        connectHint(readOnly),
        "A Lexe wallet connects read only here, so staging can't charge it.",
      );
    });

    test("says an expired connection needs connecting again, not when it "
        "ends", () {
      const standing = ExpiredWalletStanding();
      final nov2 = noon(11, 2);
      expect(
        walletLines(
          lexe(standing: standing, expiresAt: nov2),
          now: now,
        ),
        [
          "This connection ended on Nov 2. To pay with the wallet, connect the "
              "wallet again.",
        ],
      );
      expect(walletLines(lexe(standing: standing), now: now), [
        "This connection has ended. To pay with the wallet, connect the wallet "
            "again.",
      ]);
    });

    test("asks for no connection where the app takes no payment", () {
      final revoked = lexe(standing: const RevokedWalletStanding(why: ""));
      final ended = lexe(
        standing: const ExpiredWalletStanding(),
        expiresAt: noon(11, 2),
      );
      onIos(() {
        expect(walletLines(revoked, now: now), [
          "This connection was revoked, so lexe.bot can't charge the wallet.",
        ]);
        expect(walletLines(ended, now: now), [
          "This connection ended on Nov 2.",
        ]);
      });
    });
  });

  group("the history's words", () {
    test("the kinds of charge say what a web search costs, if known", () {
      expect(kindsNote(null), endsWith("your agent's web searches cost."));
      expect(
        kindsNote("75 credits"),
        endsWith("your agent's web searches cost, 75 credits each."),
      );
    });

    test("says what each entry was", () {
      final labels = {
        for (final kind in CreditKind.values) kind: entryLabel(entry(kind)),
      };
      expect(labels, {
        CreditKind.payment: "Plan",
        CreditKind.topUp: "Extra credits",
        CreditKind.adjustment: "Adjustment",
        CreditKind.compute: "Cloud's computer",
        CreditKind.models: "Models",
        CreditKind.webSearch: "Web search",
        CreditKind.other: "Other",
      });
    });

    test("dates a day's sum by its UTC day, else by day and time", () {
      final sum = CreditEntryView(
        kind: CreditKind.compute,
        at: secs(DateTime.utc(2026, 11, 12, 23, 30)),
        day: true,
        micro: -1,
      );
      expect(entryWhen(sum, now: now), "Nov 12, UTC");
      expect(
        entryWhen(entry(CreditKind.topUp), now: now),
        "Nov 12, 9:14\u202fAM",
      );
    });

    test("says a plan payment's price and months", () {
      final months = PeriodView(
        from: secs(DateTime(2026, 10, 12, 12)),
        to: secs(DateTime(2026, 11, 11, 12)),
      );
      final payment = entry(
        CreditKind.payment,
        micro: 0,
        amount: null,
        paid: r"$25",
        period: months,
      );
      expect(entryAmount(payment, now: now), (
        amount: r"$25",
        paid: null,
        under: "Oct 12 – Nov 11",
      ));
    });

    test("says what extra credits added, and paid", () {
      final extra = entry(
        CreditKind.topUp,
        micro: 25000000,
        amount: "+25,000 credits",
        paid: r"$25",
      );
      expect(entryAmount(extra), (
        amount: "+25,000 credits",
        paid: r"$25",
        under: null,
      ));
    });

    test("says what part of a credit paid what was owed", () {
      EntryAmount extra(String owed) => entryAmount(
        entry(
          CreditKind.topUp,
          micro: 10000000,
          amount: "+10,000 credits",
          paid: r"$10",
          owed: owed,
        ),
      );
      expect(extra("1,234 credits"), (
        amount: "+10,000 credits",
        paid: r"$10",
        under: "1,234 credits paid what was owed",
      ));
      expect(
        extra("10,000 credits").under,
        "10,000 credits paid what was owed",
      );
      final adjustment = entry(
        CreditKind.adjustment,
        micro: 5000000,
        amount: "+5,000 credits",
        owed: "1,000 credits",
      );
      expect(entryAmount(adjustment), (
        amount: "+5,000 credits",
        paid: null,
        under: "1,000 credits paid what was owed",
      ));
    });

    test("says where a day's charge came from", () {
      String? under(DrawnFrom? from) =>
          entryAmount(entry(CreditKind.compute, from: from)).under;
      expect(under(const AllowanceDrawnFrom()), "from weekly credits");
      expect(
        under(const BothDrawnFrom(credits: "144 credits")),
        "from weekly credits, and 144 credits from extra credits",
      );
      expect(under(const CreditsDrawnFrom()), isNull);
      expect(under(null), isNull);
    });

    test("says an adjustment's amount, with its note apart", () {
      final adjustment = entry(
        CreditKind.adjustment,
        micro: 5000000,
        amount: "+5,000 credits",
        note: "Welcome credit",
      );
      expect(entryAmount(adjustment).amount, "+5,000 credits");
    });

    test("shows a placeholder, a failure or none in the rows' place", () {
      CreditHistoryView history({
        List<CreditEntryView> entries = const [],
        bool loading = false,
        ErrorView? error,
      }) => CreditHistoryView(
        entries: entries,
        more: false,
        loading: loading,
        error: error,
      );
      const error = ErrorView(kind: ErrorKind.network, message: "Offline");
      expect(HistoryShown.of(null), HistoryShown.loading);
      expect(HistoryShown.of(history(loading: true)), HistoryShown.loading);
      expect(HistoryShown.of(history(error: error)), HistoryShown.failed);
      expect(HistoryShown.of(history()), HistoryShown.empty);
      final rows = history(entries: [entry(CreditKind.compute)], error: error);
      expect(HistoryShown.of(rows), HistoryShown.entries);
    });
  });

  // --- Over the fake --- //

  /// The fake in `scenario`, once its credit is read.
  Future<ClientStore> start(String scenario) async {
    final store = startFake(scenario);
    await until(() => store.credits.value != null);
    return store;
  }

  /// `store`'s credit, as last read.
  CreditsView creditsOf(ClientStore store) => store.credits.value!;

  group("the credit page's words on the fake", () {
    test("says what the fake may spend, and where it comes from", () async {
      final store = await start("signed_in");
      final said = Summary.of(creditsOf(store)) as SummaryLeft;
      expect(
        (said.left, said.from),
        (
          "You have 15,345 credits",
          "3,000 of this week's 5,000 weekly credits are left, and 12,345 are "
              "extra credits.",
        ),
      );
    });
  });

  group("the history on the fake", () {
    /// The fake's history, once its first page is read.
    Future<ClientStore> open(String scenario) async {
      final store = startFake(scenario);
      await until(() => store.session.value != null);
      store.dispatch(const OpenCreditsIntent());
      await until(() {
        final history = store.creditHistory.value;
        return history != null && !history.loading;
      });
      return store;
    }

    List<CreditEntryView> entries(ClientStore store) =>
        store.creditHistory.value!.entries;

    test("says each kind of row on its pages", () async {
      final store = await open("signed_in");
      expect(HistoryShown.of(store.creditHistory.value), HistoryShown.entries);
      expect(store.creditHistory.value!.more, isTrue);

      // A plan payment: its price, and its months under it.
      final payment = entries(
        store,
      ).firstWhere((e) => e.kind == CreditKind.payment);
      final paid = entryAmount(payment);
      expect(paid.amount, r"$25");
      expect(paid.under, matches(RegExp("^$fakeDay – $fakeDay\$")));

      // Extra credits: what they added, and what they paid.
      final extra = entries(
        store,
      ).firstWhere((e) => e.kind == CreditKind.topUp);
      expect(entryLabel(extra), "Extra credits");
      expect(entryAmount(extra), (
        amount: "+25,000 credits",
        paid: r"$25",
        under: "1,234 credits paid what was owed",
      ));

      // A day's charges, from the subscription credits, both or the extra
      // ones alone.
      final unders = {
        for (final e in entries(store))
          if (e.kind == CreditKind.compute) entryAmount(e).under,
      };
      expect(unders, contains("from weekly credits"));
      expect(unders, contains(null));
      expect(
        unders,
        contains(
          matches(
            RegExp(
              r"^from weekly credits, and [\d,]+ credits? from extra "
              r"credits$",
            ),
          ),
        ),
      );
      expect(
        entries(store).where((e) => e.day).map(entryWhen),
        everyElement(endsWith(", UTC")),
      );

      // The pages after it hold the rest: an adjustment, and a kind this
      // version doesn't know.
      while (store.creditHistory.value!.more) {
        final read = entries(store).length;
        store.dispatch(const MoreCreditsIntent());
        await until(() => entries(store).length > read);
      }
      final labels = entries(store).map(entryLabel).toSet();
      expect(labels, containsAll(["Adjustment", "Other"]));
      final adjustment = entries(
        store,
      ).firstWhere((e) => e.kind == CreditKind.adjustment);
      expect(adjustment.note, "Welcome credit");
    });

    test("fails a first read, then reads it again", () async {
      final store = await open("credits_fail");
      expect(HistoryShown.of(store.creditHistory.value), HistoryShown.failed);
      expect(store.creditHistory.value!.error!.message, isNotEmpty);
      store.dispatch(const RefreshCreditsIntent());
      await until(
        () =>
            HistoryShown.of(store.creditHistory.value) == HistoryShown.entries,
      );
    });
  });

  group("out of credit on the fake", () {
    test("says why on the credit page and the credit line", () async {
      final cases = {
        "signed_in": (null, "15,345 credits"),
        "plan_none": (r"^lexe\.bot needs a plan to run", "No plan"),
        "plan_lapsed": (r"^Your plan has lapsed", "Plan lapsed"),
        "plan_used_up": (r"^This week's credits are used up", "Out of credits"),
        "no_credit": (
          r"^Your balance is 420 credits below zero\. "
              r"Buy extra credits to go on\.$",
          "Credit below zero",
        ),
      };
      for (final MapEntry(key: scenario, value: (notice, line))
          in cases.entries) {
        final credits = creditsOf(await start(scenario));
        expect(
          credits.whyOutMessage,
          notice == null ? isNull : matches(RegExp(notice)),
          reason: scenario,
        );
        expect(creditLine(credits), line, reason: scenario);
      }
    });

    test("says a cloud home's wake was refused for want of it, in the "
        "core's words", () async {
      final store = startFake("no_credit");
      await until(() => store.homes.value.isNotEmpty);
      final cloud = store.homes.value.first;
      store.dispatch(WakeIntent(home: cloud.id));
      await until(() => store.homes.value.first.state is FailedHomeState);
      expect(
        homeStatus(store.homes.value.first, store.readCredit),
        store.readCredit!.whyOutMessage,
      );
    });
  });

  group("the plan on the fake", () {
    test("shows where each plan stands, and what renews it", () async {
      final ends =
          "^The plan ends on $fakeKept\\. Cloud's computer and files are kept "
          "until $fakeKept\\. Your chats won't be deleted\\.\$";
      final cases = {
        "signed_in": (
          PlanKind.subscribed,
          "^Renews on $fakeKept\$",
          "^Visa ending in 4242 pays \\\$25 on $fakeKept\\.\$",
        ),
        "plan_none": (PlanKind.none, "^\$", null),
        "plan_used_up": (
          PlanKind.subscribed,
          "^Renews on $fakeKept\$",
          "^Visa ending in 4242 pays \\\$25 on $fakeKept\\.\$",
        ),
        "plan_cancelled": (PlanKind.subscribed, "^Ends on $fakeKept\$", ends),
        "plan_comped": (
          PlanKind.subscribed,
          "^Free until $fakeKept\$",
          "^Choose a payment method to keep the plan after $fakeKept\\.\$",
        ),
        "methods": (
          PlanKind.subscribed,
          "^Renews on $fakeKept\$",
          "^Alby Hub pays \\\$25 on $fakeKept\\.\$",
        ),
        "plan_renewal_off": (PlanKind.subscribed, "^Ends on $fakeKept\$", ends),
        "plan_due": (
          PlanKind.subscribed,
          "^Payment due since $fakeKept\$",
          null,
        ),
        "plan_due_card": (
          PlanKind.subscribed,
          "^Payment due since $fakeKept\$",
          null,
        ),
        "plan_paused": (PlanKind.subscribed, "^Paused since $fakeKept\$", null),
        "plan_ended": (PlanKind.ended, "^\$", null),
        "plan_lapsed": (PlanKind.ended, "^\$", null),
        "computer_deleted": (PlanKind.none, "^\$", null),
      };
      for (final MapEntry(key: scenario, value: (kind, stands, renewal))
          in cases.entries) {
        final credits = creditsOf(await start(scenario));
        expect(planKind(credits), kind, reason: scenario);
        expect(headline(credits), matches(stands), reason: scenario);
        expect(
          renewalLine(credits),
          renewal == null ? isNull : matches(renewal),
          reason: scenario,
        );
      }
    });

    test("offers a first two months for the price of one", () async {
      for (final scenario in [
        "plan_none",
        "checkout_paid",
        "methods_no_plan",
      ]) {
        final offer = planOffer(creditsOf(await start(scenario)).offer);
        expect(
          (offer.covers, offer.after),
          ("for your first two months", r"Then $25 a month. Cancel any time."),
          reason: scenario,
        );
      }
    });

    test("says when the last plan ended, and its computer went", () async {
      final store = await start("computer_deleted");
      await until(() => store.homes.value.isNotEmpty);
      expect(
        lastPlanLine(creditsOf(store), store.homes.value),
        matches(
          RegExp(
            "^Your last plan ended on $fakeKept, and Cloud's computer was "
            "deleted on $fakeKept\\. Your chats are kept\\.\$",
          ),
        ),
      );
    });

    test("says why a payment that is due failed, and when it's tried "
        "again", () async {
      final cases = {
        "plan_due": (
          false,
          r"Your $25 payment from Alby Hub didn't go through.",
          r"Reason: The wallet has too little to pay $25",
        ),
        "plan_due_card": (
          false,
          r"Your $25 card payment didn't go through.",
          "Reason: Your card was declined.",
        ),
        "plan_paused": (
          true,
          r"Your $25 payment from Alby Hub didn't go through.",
          r"Reason: The wallet has too little to pay $25",
        ),
        "wallet_retrying": (
          false,
          r"Your $25 payment from Lexe didn't go through.",
          r"Reason: The wallet has too little to pay $25",
        ),
      };
      for (final MapEntry(key: scenario, value: (bad, heading, why))
          in cases.entries) {
        final credits = creditsOf(await start(scenario));
        final due = dueOf(credits.plan!);
        final card = dueCard(due, tried: false)!;
        expect((card.bad, card.heading), (bad, heading), reason: scenario);
        expect(card.said, [
          why,
          matches(RegExp(r"^We'll try again (today|tomorrow) at ")),
        ], reason: scenario);
        expect(
          card.after,
          startsWith(bad ? "Your agent can't run" : "Everything stays working"),
          reason: scenario,
        );
        // Only "Retry now" pays it there: nothing renews it under way.
        expect(renewalLine(credits), isNull, reason: scenario);
        expect(renews(credits), isTrue, reason: scenario);
      }
    });

    test("says an ended plan's day, and what restarting it pays for", () async {
      final ended = creditsOf(await start("plan_ended"));
      final standing = ended.plan!.standing as EndedPlanStanding;
      final words = endedWords(standing);
      expect(words.headline, matches("^Your plan ended on $fakeKept\$"));
      expect(words.why, "You turned off renewal.");
      final hint = RegExp(
        "^\\\$25 pays for the plan from today until $fakeKept\\.\$",
      );
      expect(restartHint(standing.comeback, ended.offer), matches(hint));

      // However long ago it ended, a month from today.
      final lapsed = creditsOf(await start("plan_lapsed"));
      final long = lapsed.plan!.standing as EndedPlanStanding;
      expect((long.comeback.months, long.comeback.price), (1, r"$25"));
      expect(restartHint(long.comeback, lapsed.offer), matches(hint));
    });

    test("turns the renewal off, and on", () async {
      final store = await start("signed_in");
      store.dispatch(const SetRenewalIntent(renews: false));
      await until(() => !renews(creditsOf(store)));
      expect(headline(creditsOf(store)), matches("^Ends on $fakeKept\$"));

      store.dispatch(const SetRenewalIntent(renews: true));
      await until(() => renews(creditsOf(store)));
      expect(headline(creditsOf(store)), matches("^Renews on $fakeKept\$"));
    });

    test("shows an active plan's subscription credits, under, up or "
        "over", () async {
      AllowanceView? of(ClientStore store) => creditsOf(store).plan!.allowance;
      final some = of(await start("signed_in"))!;
      expect(
        allowanceLine(some),
        startsWith("3,000 of 5,000 credits left · resets "),
      );
      final up = of(await start("no_credit"))!;
      expect(up.usedUp, isTrue);
      expect(allowanceLine(up), startsWith("Used up · resets "));
      final over = of(await start("plan_used_up"))!;
      expect(over.usedUp, isTrue);
      expect(
        allowanceLine(over),
        startsWith(
          "Over by 1,234 credits, paid first from next week's credits · ",
        ),
      );
      expect(of(await start("plan_lapsed")), isNull);
    });

    test("spends extra credits once the subscription credits are used "
        "up", () async {
      final credits = creditsOf(await start("plan_extra_in_use"));
      expect(credits.plan!.allowance!.usedUp, isTrue);
      expect(credits.balance, "8,765 credits");
      expect(extraActive(credits), isTrue);
      expect(showsExtra(credits), isTrue);
      expect(lacking(credits), isFalse);

      // Paused, they're kept for the plan's return.
      final paused = creditsOf(await start("plan_paused"));
      expect(extraActive(paused), isFalse);
      expect(
        extraAbout(paused),
        "Extra credits are kept, and work again once the plan is paid.",
      );
    });
  });

  group("the methods on the fake", () {
    test("lists each method, what it pays for, and how it stands", () async {
      final credits = creditsOf(await start("methods"));
      final methods = methodsOf(credits);
      expect(methods.map((m) => m.name), [
        "Alby Hub",
        "Coinos",
        "Visa ending in 4242",
      ]);
      expect(methods.map((m) => uses(credits, m)), [
        ["Plan"],
        ["Extra credits"],
        <String>[],
      ]);
      final [alby, coinos, _] = methods;
      expect(
        walletSummary(alby.wallet!),
        matches("^Nostr Wallet Connect · Connected $fakeDay\$"),
      );
      expect(walletLines(alby.wallet!), [
        matches("^This connection ends on $fakeDay\\.\$"),
      ]);
      // The Coinos's connection doesn't end.
      expect(walletLines(coinos.wallet!), isEmpty);
      expect(planPayer(credits)?.name, "Alby Hub");
    });

    test("says a wallet whose connection ended can't pay", () async {
      final credits = creditsOf(await start("plan_renewal_off"));
      final coinos = methodsOf(credits)[1];
      expect(coinos.pays, isFalse);
      expect(cantPay(coinos.wallet!), "The connection has ended");
      expect(walletLines(coinos.wallet!), [
        matches(
          "^This connection ended on $fakeDay\\. To pay with the wallet, "
          "connect the wallet again\\.\$",
        ),
      ]);
      final row = chooserRows(credits).firstWhere((r) => r.key == coinos.key);
      expect(row.off, isTrue);
    });

    test("says the plan's revoked wallet can't renew it", () async {
      final credits = creditsOf(await start("plan_ended"));
      final alby = methodsOf(credits).first;
      expect(cantPay(alby.wallet!), "The connection was revoked");
      expect(walletLines(alby.wallet!), [
        matches("^This connection ends on $fakeDay\\.\$"),
        "This connection was revoked, so lexe.bot can't charge the wallet. To "
            "pay with the wallet, connect the wallet again.",
        "Reason: The connection was revoked in the wallet",
      ]);
      // It stays the plan's pick, but nothing pays, and renewal is off.
      expect(keyOf(credits.methods.plan!), alby.key);
      expect(planPayer(credits), isNull);
      expect(renews(credits), isFalse);
    });

    test("offers the methods without a plan, picked for both", () async {
      final credits = creditsOf(await start("methods_no_plan"));
      expect(planKind(credits), PlanKind.none);
      final methods = methodsOf(credits);
      expect(methods.map((m) => m.name), ["Alby Hub", "Visa ending in 4242"]);
      expect(uses(credits, methods.first), ["Plan", "Extra credits"]);
      final rows = chooserRows(credits);
      expect(
        firstRow(rows, credits.methods.plan),
        "wallet:${methods.first.wallet!.id}",
      );
      expect(choiceOf(credits, rows.first.key), isNotNull);
      expect(rows.map((r) => r.key), isNot(contains("new_card")));
    });

    test("makes the card the plan's method, which holds", () async {
      final store = await start("methods");
      const card = CardPayWith();
      expect(
        opensStripe(const SetPlanMethodIntent(by: card), creditsOf(store)),
        isFalse,
      );
      store.dispatch(const SetPlanMethodIntent(by: card));
      await until(
        () =>
            creditsOf(store).methods.plan == card &&
            creditsOf(store).changing == null,
      );
      expect(planPayer(creditsOf(store))?.name, "Visa ending in 4242");
      expect(
        renewalLine(creditsOf(store)),
        matches("^Visa ending in 4242 pays \\\$25 on $fakeKept\\.\$"),
      );
    });

    test("turns a change into its spinner while it is under way", () async {
      final store = await start("methods");
      final seen = <Object?>[];
      void see() => seen.add(creditsOf(store).changing);
      store.credits.addListener(see);
      store.dispatch(const SetPlanMethodIntent(by: CardPayWith()));
      await until(
        () =>
            creditsOf(store).methods.plan == const CardPayWith() &&
            creditsOf(store).changing == null,
      );
      store.credits.removeListener(see);
      expect(seen, contains(isA<PlanMethodCreditsChange>()));
    });

    test("disconnects a wallet, which leaves the list", () async {
      final store = await start("methods");
      final coinos = methodsOf(creditsOf(store))[1];
      expect(
        disconnectConfirm(creditsOf(store), coinos).body,
        "Revoke the connection in your wallet too.",
      );
      final alby = methodsOf(creditsOf(store)).first;
      expect(
        disconnectConfirm(creditsOf(store), alby).body,
        matches(
          "^The plan renews with Alby Hub, so disconnecting ends the plan on "
          "$fakeKept unless you choose another payment method\\.",
        ),
      );
      store.dispatch(RemoveWalletIntent(id: coinos.wallet!.id));
      await until(() => methodsOf(creditsOf(store)).length == 2);
      expect(methodsOf(creditsOf(store)).map((m) => m.name), [
        "Alby Hub",
        "Visa ending in 4242",
      ]);
    });

    test(
      "names the wallet a flow connected, and the one it replaces",
      () async {
        final store = await start("signed_in");
        expect(creditsOf(store).methods.wallets, isEmpty);
        store.dispatch(const ConnectWalletIntent(how: LexeConnectHow()));
        await until(
          () => creditsOf(store).connect?.state is ConnectedConnectState,
        );
        final connect = creditsOf(store).connect!;
        final wallets = creditsOf(store).methods.wallets;
        expect(wallets, hasLength(1));
        expect(connect.wallet, wallets.single.id);
        expect(connect.replaces, isNull);
        expect(flowPanel(connect, creditsOf(store).offer), isNull);
        expect(againHow(wallets.single), const AgainFlow(LexeConnectHow()));
        store.dispatch(const DismissConnectIntent());
        await until(() => creditsOf(store).connect == null);

        // Connected again, it takes the place of the one it replaces.
        final id = wallets.single.id;
        store.dispatch(
          ConnectWalletIntent(how: const LexeConnectHow(), replaces: id),
        );
        await until(
          () => creditsOf(store).connect?.state is ConnectedConnectState,
        );
        expect(creditsOf(store).connect!.replaces, id);
        expect(creditsOf(store).methods.wallets, hasLength(1));
      },
    );

    test("says why a flow ended, and tries it again", () async {
      final store = await start("connect_rejected");
      store.dispatch(const ConnectWalletIntent(how: LexeConnectHow()));
      await until(
        () => switch (creditsOf(store).connect?.state) {
          RejectedConnectState() ||
          FailedConnectState() ||
          ExpiredConnectState() => true,
          _ => false,
        },
      );
      final panel = flowPanel(
        creditsOf(store).connect!,
        creditsOf(store).offer,
      );
      final ended = panel as EndedFlow;
      expect(ended.lines, [isNotEmpty, "Try again, or choose another wallet."]);
      expect(ended.again, const AgainFlow(LexeConnectHow()));

      final expires = await start("connect_expires");
      expires.dispatch(const ConnectWalletIntent(how: LexeConnectHow()));
      await until(
        () => creditsOf(expires).connect?.state is ExpiredConnectState,
      );
      expect(
        said(flowPanel(creditsOf(expires).connect!, creditsOf(expires).offer)),
        [
          "ended",
          [
            "The request timed out before it was approved.",
            "Try again, and approve the connection in your wallet.",
          ],
          const AgainFlow(LexeConnectHow()),
        ],
      );
    });
  });

  group("a payment on the fake", () {
    /// Every state `store`'s payment or portal shows, in order, as it sends
    /// `intent`, until `done` holds.
    Future<List<Object?>> send(
      ClientStore store,
      Intent intent,
      bool Function(CreditsView credits) done,
    ) async {
      final shown = <Object?>[];
      void show() {
        final credits = creditsOf(store);
        final state = credits.payment?.state ?? credits.portal;
        if (shown.isEmpty || shown.last != state) shown.add(state);
      }

      store.credits.addListener(show);
      store.dispatch(intent);
      await until(() => done(creditsOf(store)));
      store.credits.removeListener(show);
      return shown;
    }

    /// The fake in `scenario`, as it [send]s `intent`.
    Future<(ClientStore, List<Object?>)> pay(
      String scenario,
      Intent intent, [
      bool Function(CreditsView credits)? done,
    ]) async {
      final store = await start(scenario);
      return (store, await send(store, intent, done ?? settled));
    }

    test("pays for the plan on Stripe's page", () async {
      const intent = PayPlanIntent(by: CardPayWith());
      final (store, shown) = await pay("checkout_paid", intent);
      expect(opensStripe(intent, creditsOf(store)), isTrue);
      expect(shown.first, const StartingPaymentState());
      final ready = shown.whereType<ReadyPaymentState>().single;
      expect(ready.url, startsWith("https://checkout.invalid/pay/"));
      final credits = creditsOf(store);
      expect(credits.payment!.price, r"$25");
      expect(credits.payment!.purpose, PaymentPurpose.plan);
      expect(credits.payment!.state, isA<PaidPaymentState>());
      expect(
        paidWords(credits.payment!),
        matches(RegExp(r"^Paid\. The plan is paid until \w{3} \d+")),
      );

      // Done, the plan is active, extra credits may be bought, and the
      // months free with a first payment are spent.
      store.dispatch(const DismissPaymentIntent());
      await until(() => creditsOf(store).payment == null);
      expect(planKind(creditsOf(store)), PlanKind.subscribed);
      expect(extraActive(creditsOf(store)), isTrue);
      expect(creditsOf(store).offer.planFreeMonths, 0);
      expect(methodsOf(creditsOf(store)).map((m) => m.key), contains("card"));
    });

    test(
      "buys extra credits on Stripe's page, once the plan is paid",
      () async {
        final (store, _) = await pay(
          "checkout_paid",
          const PayPlanIntent(by: CardPayWith()),
        );
        store.dispatch(const DismissPaymentIntent());
        await until(() => creditsOf(store).payment == null);
        final before = creditsOf(store).balanceMicro;

        const buy = BuyCreditsIntent(cents: 2500, by: CardPayWith());
        final shown = await send(store, buy, settled);
        final ready = shown.whereType<ReadyPaymentState>().single;
        expect(ready.url, startsWith("https://checkout.invalid/pay/"));
        final credits = creditsOf(store);
        expect(credits.payment!.buys, topUpCreditWords(cents: 2500));
        expect(paidWords(credits.payment!), "Paid. 25,000 credits were added.");
        expect(credits.balanceMicro - before, 25000000);
      },
    );

    test("refuses extra credits out of range at once", () async {
      final (store, shown) = await pay(
        "signed_in",
        const BuyCreditsIntent(cents: 1, by: CardPayWith()),
      );
      expect(shown, hasLength(1));
      final state = creditsOf(store).payment!.state as FailedPaymentState;
      expect(state.error.message, r"You can buy from $10 to $1,000 at once.");
    });

    test("says why a payment failed", () async {
      final (store, shown) = await pay(
        "checkout_fails",
        const PayPlanIntent(by: CardPayWith()),
      );
      expect(shown.whereType<ReadyPaymentState>(), hasLength(1));
      final payment = creditsOf(store).payment!;
      expect(payment.state, isA<FailedPaymentState>());
      expect(
        failureWords(payment).heading,
        r"Your $25 card payment didn't go through.",
      );
    });

    test("says a page expired unpaid", () async {
      final (store, _) = await pay(
        "checkout_expires",
        const PayPlanIntent(by: CardPayWith()),
      );
      final payment = creditsOf(store).payment!;
      expect(payment.state, const ExpiredPaymentState());
      expect(
        expiredLine(payment),
        "The payment page expired. Nothing was charged.",
      );
    });

    test("refuses to pay for a plan paid for already", () async {
      final (store, _) = await pay(
        "signed_in",
        const PayPlanIntent(by: CardPayWith()),
      );
      final state = creditsOf(store).payment!.state as FailedPaymentState;
      expect(state.error.message, "The plan is paid for already.");
    });

    test("saves a card on Stripe's page", () async {
      const intent = AddCardIntent();
      final (store, shown) = await pay("checkout_paid", intent);
      expect(opensStripe(intent, creditsOf(store)), isTrue);
      expect(shown.whereType<ReadyPaymentState>(), hasLength(1));
      final payment = creditsOf(store).payment!;
      expect(payment.purpose, PaymentPurpose.card);
      expect(stripeLink(payment), "Add the card on Stripe");
      expect(paidWords(payment), "Your payment method is saved.");
      expect(creditsOf(store).methods.card, isNotNull);
    });

    test("retries what is due, which pays, or fails again", () async {
      for (final scenario in ["plan_due", "plan_due_card"]) {
        final (store, _) = await pay(scenario, const RetryPlanIntent());
        expect(
          creditsOf(store).payment!.state,
          isA<PaidPaymentState>(),
          reason: scenario,
        );
        store.dispatch(const DismissPaymentIntent());
        await until(() => creditsOf(store).payment == null);
        expect(
          creditsOf(store).plan!.standing,
          isA<ActivePlanStanding>(),
          reason: scenario,
        );
      }

      final (store, _) = await pay("plan_retry_fails", const RetryPlanIntent());
      final payment = creditsOf(store).payment!;
      expect(payment.state, isA<FailedPaymentState>());
      expect(
        failureWords(payment).heading,
        r"Your $25 payment from Alby Hub didn't go through.",
      );
      // Dismissed, the plan's card says it failed just now.
      store.dispatch(const DismissPaymentIntent());
      await until(() => creditsOf(store).payment == null);
      final card = dueCard(dueOf(creditsOf(store).plan!), tried: true)!;
      expect(card.said.last, "We tried just now.");
    });

    test("opens Stripe's portal, and checks a payment", () async {
      final (store, shown) = await pay(
        "signed_in",
        const OpenPortalIntent(),
        (credits) => credits.portal is ReadyPortalView,
      );
      expect(shown, [
        const StartingPortalView(),
        const ReadyPortalView(url: "https://portal.invalid/"),
      ]);
      expect(stripeLink(null), "Manage on Stripe");
      store.dispatch(const CheckPaymentIntent());
      store.dispatch(const DismissPaymentIntent());
      await until(() => creditsOf(store).portal == null);
    });
  });

  group("paying by wallet or invoice on the fake", () {
    /// Every payment state `scenario`'s fake shows, in order, as it sends
    /// `intent`, until the payment settles; `intent` is made of the
    /// scenario's credit.
    Future<(ClientStore, List<PaymentState?>)> pay(
      String scenario,
      Intent Function(CreditsView credits) intent,
    ) async {
      final store = await start(scenario);
      final shown = <PaymentState?>[];
      void show() {
        final state = creditsOf(store).payment?.state;
        if (shown.isEmpty || shown.last != state) shown.add(state);
      }

      store.credits.addListener(show);
      store.dispatch(intent(creditsOf(store)));
      await until(() => settled(creditsOf(store)));
      store.credits.removeListener(show);
      return (store, shown);
    }

    /// Pays with the account's first wallet.
    PayPlanIntent byWallet(CreditsView credits) =>
        PayPlanIntent(by: methodsOf(credits).first.by);

    test("charges the wallet for the plan, which pays", () async {
      final before = creditsOf(await start("wallet_charge_slow"));
      final wallet = methodsOf(before).first;
      expect(chooserRows(before).first.key, wallet.key);
      expect(payLabel(MethodChoice(wallet), r"$25"), r"Pay $25 with Lexe");

      final (store, shown) = await pay("wallet_charge_slow", byWallet);
      expect(shown, contains(const ChargingPaymentState()));
      final payment = creditsOf(store).payment!;
      expect(payment.method, PayMethod.wallet);
      expect(chargingLines(payment).first, "Charging your wallet…");
      expect(
        paidWords(payment),
        matches(RegExp(r"^Paid\. The plan is paid until \w{3} \d+")),
      );
    });

    test("says why the wallet refused a charge", () async {
      final (store, shown) = await pay("wallet_charge_fails", byWallet);
      expect(shown, contains(const ChargingPaymentState()));
      final payment = creditsOf(store).payment!;
      expect(payment.state, isA<FailedPaymentState>());
      expect(
        failureWords(payment).heading,
        r"Your $25 payment from Lexe didn't go through.",
      );
    });

    test("shows an invoice until it is paid, or expires", () async {
      BuyCreditsIntent buy(CreditsView _) =>
          const BuyCreditsIntent(cents: 2500, by: InvoicePayWith());
      final (paid, shownPaid) = await pay("invoice_paid", buy);
      final invoice = shownPaid.whereType<InvoicePaymentState>().single;
      expect(invoice.invoice, isNotEmpty);
      expect(invoice.sats, greaterThan(0));
      final payment = creditsOf(paid).payment!;
      expect(
        invoiceAmount(payment, invoice.sats),
        matches(RegExp(r"^[\d,]+ sats \(\$25\)$")),
      );
      expect(paidWords(payment), "Paid. 25,000 credits were added.");

      final (expired, shownExpired) = await pay("invoice_expires", buy);
      expect(shownExpired.whereType<InvoicePaymentState>(), hasLength(1));
      final lapsed = creditsOf(expired).payment!;
      expect(lapsed.state, const ExpiredPaymentState());
      expect(lapsed.method, PayMethod.invoice);
      expect(expiredLine(lapsed), "This invoice expired unpaid.");
    });

    test("says a wallet renews the plan", () async {
      final credits = creditsOf(await start("wallet_connected"));
      expect(headline(credits), matches("^Renews on $fakeKept\$"));
      expect(planPayer(credits)?.wallet, isNotNull);
      expect(
        renewalLine(credits),
        matches("^${planPayer(credits)!.name} pays \\\$25 on $fakeKept\\.\$"),
      );
    });

    test("says a wallet that can't pay can't renew the plan", () async {
      for (final scenario in ["wallet_revoked", "wallet_expired"]) {
        final credits = creditsOf(await start(scenario));
        final wallet = credits.methods.wallets.single;
        expect(wallet.pays, isFalse, reason: scenario);
        expect(cantPay(wallet), isNotNull, reason: scenario);
        expect(planPayer(credits), isNull, reason: scenario);
        expect(
          walletLines(wallet),
          contains(
            endsWith("To pay with the wallet, connect the wallet again."),
          ),
          reason: scenario,
        );
      }
    });
  });
}

/// Whether `credits`' payment settled: paid, failed or expired.
bool settled(CreditsView credits) => switch (credits.payment?.state) {
  PaidPaymentState() || FailedPaymentState() || ExpiredPaymentState() => true,
  _ => false,
};
