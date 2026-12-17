// The credit page's words and payments: from hand-made views, and from the
// fake's, over the real core.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ActivePlanStanding,
        AllowanceDrawnFrom,
        AllowanceView,
        BothDrawnFrom,
        CanView,
        ChargingPaymentState,
        ChatSummary,
        ChatsUpdate,
        CheckPaymentIntent,
        ComebackView,
        ConnectLexeIntent,
        ConnectingSyncState,
        CreditEntryView,
        CreditHistoryUpdate,
        CreditHistoryView,
        CreditKind,
        CreditsDrawnFrom,
        CreditsUpdate,
        CreditsView,
        DismissPaymentIntent,
        DrawnFrom,
        ErrorKind,
        ErrorUpdate,
        ErrorView,
        ExpiredPaymentState,
        FailedHomeState,
        FailedPaymentState,
        FailedPortalView,
        Intent,
        InvoicePaymentState,
        LiveSyncState,
        MethodsView,
        ModelPriceView,
        ModelView,
        ModelsUpdate,
        MoreCreditsIntent,
        OfferView,
        OpenCreditsIntent,
        OpenPortalIntent,
        PaidPaymentState,
        PayMethod,
        PaymentPurpose,
        PaymentState,
        PaymentView,
        PeriodView,
        PlanAction,
        PlanCheckoutIntent,
        PlanRenewal,
        PlanState,
        PlanView,
        PortalView,
        PriceView,
        ReadyPaymentState,
        ReadyPortalView,
        RefreshCreditsIntent,
        RenewsBy,
        SetRenewalIntent,
        StartingPaymentState,
        StartingPortalView,
        TopUpIntent,
        UnconfirmedPaymentState,
        WakeIntent,
        WhyOut,
        topUpCreditWords;
import 'package:flutter/foundation.dart'
    show debugDefaultTargetPlatformOverride;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/credits.dart'
    show
        EntryAmount,
        HistoryShown,
        Summary,
        SummaryLeft,
        SummaryOut,
        allowanceLine,
        allowed,
        centsOf,
        checksOnReturn,
        creditLine,
        entryAmount,
        entryLabel,
        entryWhen,
        firstEntries,
        freeTimeEnding,
        freeTimeLine,
        kindsNote,
        onStripe,
        paidWords,
        planBlock,
        planFirst,
        satsWords,
        startingDollars,
        stripeLink,
        stripeUrl,
        timeLeft,
        topUpLabel;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/chats.dart' show CreditsLabel;
import 'package:lexe_bot/widget/homes.dart' show homeStatus;
import 'package:lexe_bot/widget/qr.dart' show QrCode;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fake.dart';
import 'fixtures.dart' show RecordingLauncher, TestStore, chatSummary, syncing;

/// Nov 14, 2026, at noon in the local zone.
final now = DateTime(2026, 11, 14, 12);

/// `when`, in unix seconds.
int secs(DateTime when) => when.millisecondsSinceEpoch ~/ 1000;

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

const offer = OfferView(
  planPrice: r"$25",
  allowance: "5,000 credits",
  topUpMinCents: 500,
  topUpMin: r"$5",
  topUpDefaultCents: 2500,
  topUpDefault: r"$25",
  topUpMaxCents: 50000,
  topUpMax: r"$500",
  lexeReadOnly: false,
  planFreeMonths: 0,
  weekly: "5,000 subscription credits",
);

/// An active plan's terms, from [offer].
const terms = r"$25 a month, with 5,000 credits each week.";

/// A day of the fake's, whose clock is the machine's, as the page names it:
/// with its year once that isn't this one.
const fakeDay = r"\w{3} \d+(, \d{4})?";

/// Dec 4, 2026, at noon in the local zone, in unix seconds.
final dec4 = secs(DateTime(2026, 12, 4, 12));

CreditsView credits({
  int balanceMicro = 12345000000,
  bool outOfCredit = false,
  WhyOut? whyOut,
  String? whyOutMessage,
  String? spendable,
  String? spendableFrom,
  PlanView? plan,
  PlanAction can = PlanAction.manage,
  List<PayMethod>? planBy,
  List<PayMethod>? topUpBy,
  PaymentView? payment,
  PortalView? portal,
  OfferView offerView = offer,
}) => CreditsView(
  balanceMicro: balanceMicro,
  balance: "12,345 credits",
  spendable: spendable ?? (outOfCredit ? "0 credits" : "17,345 credits"),
  spendableFrom: spendableFrom,
  outOfCredit: outOfCredit,
  whyOut: whyOut,
  whyOutMessage: whyOutMessage,
  plan: plan,
  can: CanView(
    plan: can,
    planBy:
        planBy ??
        (can == PlanAction.manage ? const [] : const [PayMethod.card]),
    topUpBy:
        topUpBy ??
        (plan?.state == PlanState.active ? const [PayMethod.card] : const []),
    connectWallet: false,
    addCard: false,
    invoice: false,
  ),
  offer: offerView,
  payment: payment,
  portal: portal,
  methods: MethodsView(wallets: []),
);

/// A plan, which renews while something renews it, unless `renewal` says.
PlanView plan(
  PlanState state, {
  int? paidUntil,
  RenewsBy? renewsBy = RenewsBy.card,
  PlanRenewal? renewal,
  PayMethod method = PayMethod.card,
  AllowanceView? allowance,
  ComebackView? comeback,
}) => PlanView(
  name: "lexe.bot",
  state: state,
  paidUntil: paidUntil ?? dec4,
  renewsBy: renewsBy,
  renewal: renewal ?? (renewsBy == null ? null : PlanRenewal.renews),
  method: method,
  allowance: allowance,
  comeback: comeback,
  standing: ActivePlanStanding(
    until: paidUntil ?? dec4,
    renews: true,
    free: false,
  ),
);

/// Expects `credits`' plan block, as of [now], to say `lines`, and its
/// `buttons`, each its label, what it sends, and its note.
void expectBlock(
  CreditsView credits,
  List<String> lines, [
  List<(String, Intent, String?)> buttons = const [],
]) {
  final block = planBlock(credits, now: now);
  expect(block.lines, lines);
  expect([
    for (final (:label, :intent, :note) in block.buttons) (label, intent, note),
  ], buttons);
}

/// What the plan includes, from [offer].
const includes = [
  "Your own cloud computer, storage included",
  "5,000 credits to use each week",
];

/// `credits`' plan on offer as of [now], its parts in order: its price,
/// what that covers, what is paid after, and what it includes.
List<Object?>? offerOf(CreditsView credits) =>
    switch (planBlock(credits, now: now).offer) {
      (:final price, :final covers, :final after, :final includes) => [
        price,
        covers,
        after,
        includes,
      ],
      null => null,
    };

/// The credit page over `credits`, `height` tall, by default enough to build
/// all of it, and what it sends from now.
Future<TestStore> openPage(
  WidgetTester tester,
  CreditsView credits, {
  double height = 3000,
}) async {
  tester.view.physicalSize = Size(800, height) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()
    ..signIn()
    ..apply(CreditsUpdate(credits: credits));
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: CreditsPage(store: t.store),
    ),
  );
  t.dispatched.clear();
  return t;
}

void main() {
  setUpAll(date_format.initializeDateLocaleData);

  group("out of credit", () {
    test("says why on the credit line", () {
      final cases = {
        WhyOut.noPlan: "No plan",
        WhyOut.broken: "No plan",
        WhyOut.lapsed: "Plan lapsed",
        WhyOut.usedUp: "Allowance used up",
        WhyOut.belowZero: "Credit below zero",
        WhyOut.unknown: "0 credits",
        null: "0 credits",
      };
      for (final MapEntry(key: why, value: line) in cases.entries) {
        final out = credits(outOfCredit: true, whyOut: why);
        expect(creditLine(out), line, reason: "$why");
      }
    });

    test("says what may be spent while in credit", () {
      expect(creditLine(credits()), "17,345 credits");
    });
  });

  group("the plan block", () {
    /// The plan on offer from [offer], which has no months free.
    final offered = [r"$25", "a month", "Cancel any time.", includes];

    test("offers the plan without one, and once it broke, saying so first", () {
      const startIt = (
        "Start the plan",
        PlanCheckoutIntent(method: PayMethod.card),
        null,
      );
      final none = credits(can: PlanAction.start);
      expectBlock(none, [], [startIt]);
      expect(offerOf(none), offered);
      final broken = credits(
        plan: plan(PlanState.broken, renewsBy: null),
        can: PlanAction.start,
      );
      expectBlock(broken, ["The plan ended on Dec 4."], [startIt]);
      expect(offerOf(broken), offered);
    });

    test("says when an active plan renews, or ends, and its terms", () {
      const manage = ("Manage on Stripe", OpenPortalIntent(), null);
      expectBlock(
        credits(plan: plan(PlanState.active)),
        ["Renews on Dec 4", terms],
        [manage, ("Stop renewal", const SetRenewalIntent(renews: false), null)],
      );
      expect(offerOf(credits(plan: plan(PlanState.active))), isNull);
      final cancelled = plan(
        PlanState.active,
        renewsBy: null,
        renewal: PlanRenewal.ends,
      );
      expectBlock(
        credits(plan: cancelled),
        ["Ends on Dec 4", terms],
        [
          ("Resume renewal", const SetRenewalIntent(renews: true), null),
          manage,
        ],
      );
      // Nothing can resume it.
      final paid = plan(PlanState.active, renewsBy: null);
      expectBlock(credits(plan: paid), ["Paid until Dec 4", terms], [manage]);
      expectBlock(
        credits(plan: paid, can: PlanAction.addCard),
        ["Paid until Dec 4", terms],
        [
          (
            "Add a card",
            const PlanCheckoutIntent(method: PayMethod.card),
            "The plan ends then unless a card is added.",
          ),
        ],
      );
      // A plan Lexe gave is free, not paid.
      final comped = plan(
        PlanState.active,
        renewsBy: null,
        method: PayMethod.comp,
      );
      expect(planBlock(credits(plan: comped), now: now).lines, [
        "Free until Dec 4",
        terms,
      ]);
    });

    test("says what coming back to a lapsed plan costs", () {
      final back = ComebackView(
        months: 2,
        price: r"$50",
        paidUntil: secs(DateTime(2027, 1, 4, 12)),
        breaksAt: secs(DateTime(2026, 12, 19, 12)),
      );
      final lapsed = plan(PlanState.lapsed, renewsBy: null, comeback: back);
      expectBlock(
        credits(plan: lapsed, can: PlanAction.comeBack),
        [
          r"The plan ended on Dec 4. Pay $50 to come back: that covers it "
              "until Jan 4, 2027.",
          "Pay by Dec 19 to keep your computer and its files.",
        ],
        [(r"Pay $50", const PlanCheckoutIntent(method: PayMethod.card), null)],
      );
      expect(offerOf(credits(plan: lapsed, can: PlanAction.comeBack)), isNull);
      // Without what it costs, only that it ended.
      final bare = plan(PlanState.lapsed, renewsBy: null);
      expectBlock(
        credits(plan: bare, can: PlanAction.comeBack),
        ["The plan ended on Dec 4."],
        [("Pay", const PlanCheckoutIntent(method: PayMethod.card), null)],
      );
    });

    test("says a first payment's months free after the price, where it "
        "takes payment", () {
      OfferView offering(int free) => OfferView(
        planPrice: offer.planPrice,
        allowance: offer.allowance,
        topUpMinCents: offer.topUpMinCents,
        topUpMin: offer.topUpMin,
        topUpDefaultCents: offer.topUpDefaultCents,
        topUpDefault: offer.topUpDefault,
        topUpMaxCents: offer.topUpMaxCents,
        topUpMax: offer.topUpMax,
        lexeReadOnly: offer.lexeReadOnly,
        planFreeMonths: free,
        weekly: "5,000 subscription credits",
      );
      const two = " Your first two months for the price of one.";
      final start = credits(can: PlanAction.start, offerView: offering(1));
      expect(offerOf(start), [
        r"$25",
        "for your first two months",
        r"Then $25 a month. Cancel any time.",
        includes,
      ]);
      final three = credits(can: PlanAction.start, offerView: offering(2));
      expect(offerOf(three)?[1], "for your first 3 months");
      final comped = plan(
        PlanState.active,
        renewsBy: null,
        method: PayMethod.comp,
      );
      expect(
        planBlock(
          credits(plan: comped, offerView: offering(2)),
          now: now,
        ).lines,
        [
          "Free until Dec 4",
          "$terms Your first 3 months for the price of one.",
        ],
      );
      final back = ComebackView(
        months: 1,
        price: r"$25",
        paidUntil: secs(DateTime(2027, 1, 4, 12)),
        breaksAt: secs(DateTime(2026, 12, 19, 12)),
      );
      final lapsed = credits(
        plan: plan(PlanState.lapsed, renewsBy: null, comeback: back),
        can: PlanAction.comeBack,
        offerView: offering(1),
      );
      expect(
        planBlock(lapsed, now: now).lines.first,
        r"The plan ended on Dec 4. Pay $25 to come back: that covers it until "
        "Jan 4, 2027.$two",
      );

      // Where the app takes no payment, as on iOS, they go unsaid, as does
      // the way to cancel.
      debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      expect(offerOf(start), [r"$25", "a month", null, includes]);
      expect(offerOf(credits(can: PlanAction.start)), [
        r"$25",
        "a month",
        null,
        includes,
      ]);
    });

    test("asks for an update to show a plan it can't read", () {
      final unknown = credits(
        plan: plan(PlanState.unknown),
        can: PlanAction.start,
      );
      expectBlock(unknown, ["Update lexe.bot to see the plan."]);
      expect(offerOf(unknown), isNull);
    });
  });

  group("the end of a plan Lexe gave", () {
    final comped = plan(
      PlanState.active,
      renewsBy: null,
      method: PayMethod.comp,
    );
    const ends = "Your free time ends Dec 4. Add a card to keep going.";

    /// Noon on `day` of `month` of 2026, in the local zone.
    DateTime noon(int month, int day) => DateTime(2026, month, day, 12);

    test("says so in its last 7 days, and on the last that it is today", () {
      expect(freeTimeEnding(comped, now: noon(11, 26)), isNull);
      expect(freeTimeEnding(comped, now: noon(11, 27)), ends);
      expect(freeTimeEnding(comped, now: noon(12, 3)), ends);
      expect(
        freeTimeEnding(comped, now: noon(12, 4)),
        "Your free time ends today. Add a card to keep going.",
      );
      // The plan is over.
      expect(freeTimeEnding(comped, now: noon(12, 5)), isNull);
    });

    test("says nothing of a plan something pays for", () {
      final at = noon(12, 3);
      final paid = plan(PlanState.active, renewsBy: null);
      expect(freeTimeEnding(paid, now: at), isNull);
      final renews = plan(PlanState.active, method: PayMethod.comp);
      expect(freeTimeEnding(renews, now: at), isNull);
      // A card that stopped renewing it can resume it.
      final stopped = plan(
        PlanState.active,
        renewsBy: null,
        renewal: PlanRenewal.ends,
        method: PayMethod.comp,
      );
      expect(freeTimeEnding(stopped, now: at), isNull);
    });

    test("says it by a new chat's greeting in place of saying it is free", () {
      expect(
        freeTimeLine(comped, 0, now: noon(11, 26)),
        "lexe.bot is free for you until Dec 4.",
      );
      expect(freeTimeLine(comped, 0, now: noon(12, 3)), ends);
      expect(freeTimeLine(comped, 1, now: noon(12, 3)), isNull);
    });

    /// A plan Lexe gave that ends `days` from today, by the device's clock.
    PlanView endsIn(int days) {
      final today = DateTime.now();
      return plan(
        PlanState.active,
        paidUntil: secs(
          DateTime(today.year, today.month, today.day + days, 12),
        ),
        renewsBy: null,
        method: PayMethod.comp,
      );
    }

    Future<TestStore> pumpWide(
      WidgetTester tester,
      List<ChatSummary> chats,
      PlanView plan,
    ) async {
      tester.view.physicalSize =
          const Size(1280, 800) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      final t = TestStore()
        ..signIn()
        ..apply(ChatsUpdate(chats: chats))
        ..apply(
          CreditsUpdate(
            credits: credits(plan: plan, can: PlanAction.addCard),
          ),
        );
      await tester.pumpWidget(LexeBotApp(store: t.store));
      await tester.pump();
      return t;
    }

    testWidgets("says so by the credit line, which leads to the credit page", (
      tester,
    ) async {
      final plan = endsIn(3);
      final chats = [chatSummary("a", "Look at my notes")];
      await pumpWide(tester, chats, plan);
      final day = date_format.formatDay(plan.paidUntil * 1000);
      final line = find.text(
        "Your free time ends $day. Add a card to keep going.",
      );
      expect(line, findsOneWidget);
      await tester.tap(line);
      await tester.pumpAndSettle();
      expect(find.byType(CreditsPage), findsOneWidget);
    });

    testWidgets(
      "says so by a new chat's greeting in place of saying it is free",
      (tester) async {
        final t = await pumpWide(tester, const [], endsIn(8));
        final free = find.textContaining(RegExp(r"^lexe\.bot is free for you"));
        final ending = find.textContaining(RegExp(r"^Your free time ends "));
        expect(free, findsOneWidget);
        expect(ending, findsNothing);

        t.apply(CreditsUpdate(credits: credits(plan: endsIn(3))));
        await tester.pump();
        expect(free, findsNothing);
        // By the greeting, and by the credit line.
        expect(ending, findsNWidgets(2));
      },
    );
  });

  testWidgets("a plan Lexe gave says it is free by a new chat's greeting, "
      "until the account has a chat", (tester) async {
    tester.view.physicalSize =
        const Size(1280, 800) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final comped = plan(
      PlanState.active,
      renewsBy: null,
      method: PayMethod.comp,
    );
    final t = TestStore()
      ..signIn()
      ..apply(const ChatsUpdate(chats: []))
      ..apply(CreditsUpdate(credits: credits(plan: comped)));
    await tester.pumpWidget(LexeBotApp(store: t.store));
    await tester.pump();
    final free = find.textContaining(
      RegExp(r"^lexe\.bot is free for you until Dec 4\b"),
    );
    expect(free, findsOneWidget);

    t.apply(ChatsUpdate(chats: [chatSummary("a", "Look at my notes")]));
    await tester.pump();
    expect(free, findsNothing);

    // A paid month says nothing of it.
    t
      ..apply(const ChatsUpdate(chats: []))
      ..apply(
        CreditsUpdate(
          credits: credits(plan: plan(PlanState.active, renewsBy: null)),
        ),
      );
    await tester.pump();
    expect(free, findsNothing);
    expect(find.text("What should we do?"), findsOneWidget);
  });

  testWidgets("a plan Lexe gave waits for a first sync to list the chats", (
    tester,
  ) async {
    tester.view.physicalSize =
        const Size(1280, 800) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final comped = plan(
      PlanState.active,
      renewsBy: null,
      method: PayMethod.comp,
    );
    final t = TestStore()
      ..signIn()
      ..apply(syncing(const ConnectingSyncState(), firstSync: true))
      ..apply(const ChatsUpdate(chats: []))
      ..apply(CreditsUpdate(credits: credits(plan: comped)));
    await tester.pumpWidget(LexeBotApp(store: t.store));
    await tester.pump();
    final free = find.textContaining(RegExp(r"^lexe\.bot is free for you"));
    expect(find.text("What should we do?"), findsOneWidget);
    expect(free, findsNothing);

    t.apply(syncing(const LiveSyncState()));
    await tester.pump();
    expect(free, findsOneWidget);
  });

  group("the credit page's first lines, by the account's state", () {
    final resets = secs(DateTime(2026, 11, 16, 9));
    const usedUp =
        "This week's subscription credits are used up. Buy extra credits to go "
        "on now, or wait for them to reset.";
    const noPlan = "lexe.bot needs its plan to run. Start it to go on.";

    // The core's words for each state, as its tests have them, and what the
    // page says first, then the allowance's line before its reset. The web's
    // `summary.test.ts` has the same rows.
    final states = [
      (
        state: "a fresh week",
        why: null,
        spendable: "5,000 credits",
        from: "5,000 of this week's 5,000 subscription credits, and 0 extra.",
        allowance: (left: "5,000", usedUp: false, over: null),
        top: [
          "5,000 credits left",
          "5,000 of this week's 5,000 subscription credits, and 0 extra.",
        ],
        line: "5,000 of 5,000 credits left · resets ",
      ),
      (
        state: "a week part used",
        why: null,
        spendable: "3,515 credits",
        from: "3,515 of this week's 5,000 subscription credits, and 0 extra.",
        allowance: (left: "3,515", usedUp: false, over: null),
        top: [
          "3,515 credits left",
          "3,515 of this week's 5,000 subscription credits, and 0 extra.",
        ],
        line: "3,515 of 5,000 credits left · resets ",
      ),
      (
        state: "under a credit left",
        why: null,
        spendable: "under 1 credit",
        from: null,
        allowance: (left: "0", usedUp: true, over: null),
        top: ["under 1 credit left"],
        line: "Used up · resets ",
      ),
      (
        state: "the allowance used up",
        why: usedUp,
        spendable: "0 credits",
        from: null,
        allowance: (left: "0", usedUp: true, over: null),
        top: [usedUp],
        line: "Used up · resets ",
      ),
      (
        state: "owing past it, with credits added",
        why: null,
        spendable: "7,999 credits",
        from:
            "None of this week's 5,000 subscription credits, and 10,000 extra, less 2,001 owed.",
        allowance: (left: "0", usedUp: true, over: "2,001 credits"),
        top: [
          "7,999 credits left",
          "None of this week's 5,000 subscription credits, and 10,000 extra, less 2,001 owed.",
        ],
        line: "Over by 2,001 credits, paid first from the next allowance · ",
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
        final said = Summary.of(
          credits(
            outOfCredit: row.why != null,
            whyOutMessage: row.why,
            spendable: row.spendable,
            spendableFrom: row.from,
          ),
        );
        expect(switch (said) {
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

  group("the credit page's words", () {
    test("the kinds of charge say what a web search costs, if known", () {
      expect(kindsNote(null), endsWith("its web searches cost."));
      expect(
        kindsNote("75 credits"),
        endsWith("its web searches cost, 75 credits each."),
      );
    });

    const worth =
        r"1,000 credits are worth $1. Your agent's models and web searches "
        "use them, as do its cloud computer's time awake and the data it "
        "sends.";
    const kinds =
        "Cloud computer is the time your agent's computer is awake, and the "
        "data it sends. Models is what the AI models charge for its replies, "
        "and what its web searches cost.";

    testWidgets("says what is left first, then the plan, the models' prices "
        "and what each charge is", (tester) async {
      final resets = secs(DateTime(2026, 11, 16, 9));
      final allowance = AllowanceView(
        size: "5,000",
        left: "3,515",
        percentUsed: 29,
        usedUp: false,
        resetsAt: resets,
      );
      final t = await openPage(
        tester,
        credits(
          spendable: "3,515 credits",
          spendableFrom:
              "3,515 of this week's 5,000 subscription credits, and 0 extra.",
          plan: plan(PlanState.active, allowance: allowance),
        ),
      );
      expect(find.text("MODEL PRICES"), findsNothing);
      t.apply(
        const ModelsUpdate(
          models: [
            ModelView(
              id: "glm-5.3",
              name: "GLM 5.3",
              default_: true,
              price: ModelPriceView(
                reads: PriceView(perWords: "1.3", perTokens: "900"),
                recent: PriceView(perWords: "0.02", perTokens: "15"),
                writes: PriceView(perWords: "3.0", perTokens: "2,175"),
              ),
              seesImages: false,
            ),
          ],
        ),
      );
      t.apply(
        CreditHistoryUpdate(
          history: CreditHistoryView(
            entries: [entry(CreditKind.compute)],
            more: false,
            loading: false,
          ),
        ),
      );
      await tester.pump();

      // Top to bottom in this order.
      final said = [
        "3,515 credits left",
        "3,515 of this week's 5,000 subscription credits, and 0 extra.",
        worth,
        "ADDED CREDITS",
        "PLAN",
        r"$25 a month, with 5,000 credits each week.",
        "3,515 of 5,000 credits left · resets "
            "${date_format.formatDayAndTime(resets * 1000)}",
        "MODEL PRICES",
        "Models are priced in credits.",
        "HISTORY",
        kinds,
        "Cloud computer",
      ];
      final tops = [
        for (final text in said) tester.getTopLeft(find.text(text)).dy,
      ];
      expect(tops, [...tops]..sort());
    });

    testWidgets("says why nothing is left in its place", (tester) async {
      const usedUp =
          "This week's subscription credits are used up. Buy extra credits to "
          "go on now, or wait for them to reset.";
      await openPage(
        tester,
        credits(
          outOfCredit: true,
          whyOut: WhyOut.usedUp,
          whyOutMessage: usedUp,
          plan: plan(PlanState.active),
        ),
      );
      expect(find.text(usedUp), findsOneWidget);
      expect(find.text(worth), findsOneWidget);
      expect(find.textContaining("credits left"), findsNothing);
    });

    testWidgets("shows the history's first few entries, then the page read, "
        "then reads the next", (tester) async {
      final t = await openPage(tester, credits(plan: plan(PlanState.active)));
      void read(int entries, {bool more = true, ErrorView? error}) => t.apply(
        CreditHistoryUpdate(
          history: CreditHistoryView(
            entries: List.filled(entries, entry(CreditKind.compute)),
            more: more,
            loading: false,
            error: error,
          ),
        ),
      );
      final rows = find.text("Cloud computer");
      final loadMore = find.text("Load more");

      read(6);
      await tester.pump();
      expect(rows, findsNWidgets(firstEntries));

      // The first press shows what was read, reading nothing.
      await tester.tap(loadMore);
      await tester.pump();
      expect(rows, findsNWidgets(6));
      expect(t.dispatched, isEmpty);

      // Later presses read the next page, which may fail.
      await tester.tap(loadMore);
      expect(t.dispatched, const [MoreCreditsIntent()]);
      const offline = ErrorView(kind: ErrorKind.network, message: "Offline");
      read(6, error: offline);
      await tester.pump();
      expect(find.text("Offline"), findsOneWidget);
      expect(find.text("Try again"), findsOneWidget);

      // "Refresh" keeps the list open.
      await tester.tap(find.text("Refresh"));
      read(6);
      await tester.pump();
      expect(rows, findsNWidgets(6));
      expect(loadMore, findsOneWidget);
    });

    testWidgets("shows the history's whole first page without a button, if "
        "that is all and it is short", (tester) async {
      final t = await openPage(tester, credits(plan: plan(PlanState.active)));
      t.apply(
        CreditHistoryUpdate(
          history: CreditHistoryView(
            entries: List.filled(firstEntries, entry(CreditKind.compute)),
            more: false,
            loading: false,
          ),
        ),
      );
      await tester.pump();
      expect(find.text("Cloud computer"), findsNWidgets(firstEntries));
      expect(find.text("Load more"), findsNothing);
    });

    test("says what the fake may spend, and where it comes from", () async {
      final store = startFake("signed_in");
      await until(() => store.credits.value != null);
      final said = Summary.of(store.credits.value!) as SummaryLeft;
      expect(
        (said.left, said.from),
        (
          "15,345 credits left",
          "3,000 of this week's 5,000 subscription credits, and 12,345 extra.",
        ),
      );
    });
  });

  group("a payment's words", () {
    PaymentView payment(
      PaymentPurpose purpose,
      PaymentState state, {
      String? price = r"$25",
      String? buys,
    }) => PaymentView(
      purpose: purpose,
      method: PayMethod.card,
      price: price,
      months: purpose == PaymentPurpose.plan && price != null ? 1 : null,
      buys: buys,
      sats: null,
      state: state,
    );

    test("says what a paid payment did", () {
      final plan = payment(
        PaymentPurpose.plan,
        PaidPaymentState(paidUntil: dec4),
      );
      expect(paidWords(plan, now: now), "Paid. The plan is paid until Dec 4.");
      final card = payment(
        PaymentPurpose.plan,
        const PaidPaymentState(),
        price: null,
      );
      expect(paidWords(card), "Payment method saved.");
      final topUp = payment(
        PaymentPurpose.topUp,
        const PaidPaymentState(),
        buys: "25,000 credits",
      );
      expect(paidWords(topUp), "Paid. 25,000 credits added.");
    });

    test("links to Stripe's page by what it is for", () {
      const ready = ReadyPaymentState(url: "https://pay", expiresAt: 0);
      expect(stripeLink(null), "Manage on Stripe");
      expect(
        stripeLink(payment(PaymentPurpose.plan, ready, price: null)),
        "Add the card on Stripe",
      );
      for (final purpose in PaymentPurpose.values) {
        expect(
          stripeLink(payment(purpose, ready)),
          "Continue on Stripe",
          reason: "$purpose",
        );
      }
    });

    test("opens a ready page, and checks one coming or open", () {
      const ready = ReadyPaymentState(url: "https://pay", expiresAt: 0);
      final paying = credits(payment: payment(PaymentPurpose.plan, ready));
      expect(stripeUrl(paying), "https://pay");
      expect(onStripe(paying), isTrue);
      final portal = credits(portal: const ReadyPortalView(url: "https://p"));
      expect(stripeUrl(portal), "https://p");
      expect(onStripe(portal), isTrue);
      final opening = credits(portal: const StartingPortalView());
      expect((stripeUrl(opening), onStripe(opening)), (null, true));
      for (final ended in [
        const PaidPaymentState(),
        const ExpiredPaymentState(),
        const FailedPaymentState(
          error: ErrorView(kind: ErrorKind.other, message: "No"),
        ),
      ]) {
        final done = credits(payment: payment(PaymentPurpose.plan, ended));
        expect((stripeUrl(done), onStripe(done)), (null, false));
      }
      final failed = credits(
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
        "in credit": (credits(), false),
        "on Stripe": (
          credits(payment: payment(PaymentPurpose.plan, ready)),
          true,
        ),
        "out of credit": (credits(outOfCredit: true), true),
        "a charge unconfirmed": (
          credits(
            outOfCredit: true,
            payment: payment(PaymentPurpose.plan, unsure),
          ),
          false,
        ),
      };
      for (final MapEntry(key: what, value: (credits, checks))
          in cases.entries) {
        expect(checksOnReturn(credits), checks, reason: what);
      }
    });
  });

  group("a top-up's amount", () {
    test("reads dollars as typed, in cents", () {
      final cases = {
        "25": 2500,
        " 25.5 ": 2550,
        "25.50": 2550,
        "0.05": 5,
        "999999999999": 99999999999900,
        "": null,
        "25.": null,
        ".5": null,
        "25.505": null,
        "-5": null,
        "1e3": null,
        "2,500": null,
        // Its cents would overflow `int` and wrap to 584.
        "184467440737095522": null,
      };
      for (final MapEntry(key: typed, value: cents) in cases.entries) {
        expect(centsOf(typed), cents, reason: typed);
      }
    });

    test("starts at the top-up the offer suggests", () {
      String start(int cents) => startingDollars(
        OfferView(
          planPrice: offer.planPrice,
          allowance: offer.allowance,
          topUpMinCents: offer.topUpMinCents,
          topUpMin: offer.topUpMin,
          topUpDefaultCents: cents,
          topUpDefault: "",
          topUpMaxCents: offer.topUpMaxCents,
          topUpMax: offer.topUpMax,
          lexeReadOnly: false,
          planFreeMonths: 0,
          weekly: "5,000 subscription credits",
        ),
      );
      expect([2500, 2550, 5].map(start), ["25", "25.50", "0.05"]);
    });

    test("allows a top-up within the offer", () {
      final cents = [499, 500, 50000, 50001];
      expect(cents.map((c) => allowed(c, offer)), [false, true, true, false]);
    });
  });

  group("while no top-up can be paid", () {
    test("leads to the plan to start, or to restart once it lapsed", () {
      const rest = "to use your credits.";
      const start = (link: "Start a plan", rest: rest);
      expect(planFirst(credits()), start);
      expect(planFirst(credits(plan: plan(PlanState.broken))), start);
      expect(planFirst(credits(plan: plan(PlanState.lapsed))), (
        link: "Restart your plan",
        rest: rest,
      ));
      for (final state in [PlanState.active, PlanState.unknown]) {
        expect(planFirst(credits(plan: plan(state))), isNull, reason: "$state");
      }
    });

    test("says credits are to get, with none left over", () {
      final none = credits(balanceMicro: 0);
      expect(planFirst(none)?.rest, "to get credits.");
    });

    testWidgets("says what credits are for, and brings the plan to the top", (
      tester,
    ) async {
      final t = await openPage(
        tester,
        credits(
          balanceMicro: 0,
          can: PlanAction.start,
          planBy: const [PayMethod.card],
        ),
        height: 500,
      );
      const said =
          "Credits are used to pay for chatting and your cloud computer. "
          "Start a plan to get credits.";
      await tester.scrollUntilVisible(find.text(said, findRichText: true), 100);
      final top = tester.getBottomLeft(find.byType(AppBar)).dy;
      final plan = find.text("PLAN", skipOffstage: false);
      final atTop = inInclusiveRange(top, top + 40);
      expect(tester.getTopLeft(plan).dy, isNot(atTop));

      await tester.tapOnText(find.textRange.ofSubstring("Start a plan"));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(plan).dy, atTop);
      expect(t.dispatched, isEmpty);
    });
  });

  group("the history's words", () {
    test("says what each entry was", () {
      final labels = {
        for (final kind in CreditKind.values) kind: entryLabel(entry(kind)),
      };
      expect(labels, {
        CreditKind.payment: "Plan",
        CreditKind.topUp: "Top-up",
        CreditKind.adjustment: "Adjustment",
        CreditKind.compute: "Cloud computer",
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

    test("says what a top-up added, and paid", () {
      final topUp = entry(
        CreditKind.topUp,
        micro: 25000000,
        amount: "+25,000 credits",
        paid: r"$25",
      );
      expect(entryAmount(topUp), (
        amount: "+25,000 credits",
        paid: r"$25",
        under: null,
      ));
    });

    test("says what part of a credit paid what was owed", () {
      EntryAmount topUp(String owed) => entryAmount(
        entry(
          CreditKind.topUp,
          micro: 10000000,
          amount: "+10,000 credits",
          paid: r"$10",
          owed: owed,
        ),
      );
      expect(topUp("1,234 credits"), (
        amount: "+10,000 credits",
        paid: r"$10",
        under: "1,234 credits paid what was owed",
      ));
      expect(
        topUp("10,000 credits").under,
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
      expect(under(const AllowanceDrawnFrom()), "from the allowance");
      expect(
        under(const BothDrawnFrom(credits: "144 credits")),
        "from the allowance, and 144 credits",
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

      // A top-up: its credits, and what it paid.
      final topUp = entries(
        store,
      ).firstWhere((e) => e.kind == CreditKind.topUp);
      expect(entryAmount(topUp), (
        amount: "+25,000 credits",
        paid: r"$25",
        under: "1,234 credits paid what was owed",
      ));

      // A day's charges, from the allowance, both or the credits alone.
      final unders = {
        for (final e in entries(store))
          if (e.kind == CreditKind.compute) entryAmount(e).under,
      };
      expect(unders, contains("from the allowance"));
      expect(unders, contains(null));
      expect(
        unders,
        contains(matches(RegExp(r"^from the allowance, and [\d,]+ credits?$"))),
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
        "plan_none": (r"^lexe\.bot needs its plan to run", "No plan"),
        "plan_lapsed": (r"^The plan has lapsed", "Plan lapsed"),
        "plan_used_up": (
          r"^This week's subscription credits are used up",
          "Allowance used up",
        ),
        "no_credit": (
          r"^Your balance is 420 credits below zero\. "
              r"Buy extra credits to go on\.$",
          "Credit below zero",
        ),
      };
      for (final MapEntry(key: scenario, value: (notice, line))
          in cases.entries) {
        final store = startFake(scenario);
        await until(() => store.credits.value != null);
        final credits = store.credits.value!;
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
    /// The fake's credits, once read.
    Future<ClientStore> start(String scenario) async {
      final store = startFake(scenario);
      await until(() => store.credits.value != null);
      return store;
    }

    test("shows each plan, and what may be done about it", () async {
      const renews = ["Manage on Stripe", "Stop renewal"];
      String exactly(String line) => "^${RegExp.escape(line)}\$";
      final cases = {
        "signed_in": (["^Renews on $fakeDay\$", exactly(terms)], renews, null),
        "plan_none": (const <String>[], ["Start the plan"], null),
        "plan_used_up": ([r"^Renews on ", exactly(terms)], renews, null),
        "plan_lapsed": (
          [
            "^The plan ended on $fakeDay"
                r"\. Pay \$50 to come back: that covers it until ",
            r"^Pay by ",
          ],
          [r"Pay $50"],
          null,
        ),
        "plan_cancelled": (
          [r"^Ends on ", exactly(terms)],
          ["Resume renewal", "Manage on Stripe"],
          null,
        ),
        "plan_comped": (
          [r"^Free until ", exactly(terms)],
          ["Add a card"],
          "The plan ends then unless a card is added.",
        ),
      };
      for (final MapEntry(key: scenario, value: (said, labels, note))
          in cases.entries) {
        final store = await start(scenario);
        final (:lines, offer: _, :buttons, onWeb: _) = planBlock(
          store.credits.value!,
        );
        expect(lines, [
          for (final line in said) matches(line),
        ], reason: scenario);
        expect(buttons.map((b) => b.label), labels, reason: scenario);
        expect(buttons.last.note, note, reason: scenario);
      }
    });

    test("offers a first two months for the price of one", () async {
      for (final scenario in ["plan_none", "checkout_paid"]) {
        final store = await start(scenario);
        final offer = planBlock(store.credits.value!).offer!;
        expect(
          (offer.covers, offer.after),
          ("for your first two months", r"Then $25 a month. Cancel any time."),
          reason: scenario,
        );
      }
    });

    test("stops the renewal, and resumes it", () async {
      final store = await start("signed_in");
      String line() => planBlock(store.credits.value!).lines.first;
      PlanRenewal? renewal() => store.credits.value!.plan!.renewal;

      store.dispatch(const SetRenewalIntent(renews: false));
      await until(() => renewal() == PlanRenewal.ends);
      expect(line(), matches("^Ends on $fakeDay\$"));

      store.dispatch(const SetRenewalIntent(renews: true));
      await until(() => renewal() == PlanRenewal.renews);
      expect(line(), matches("^Renews on $fakeDay\$"));
    });

    test("shows an active plan's allowance, under, up or over", () async {
      final some = (await start("signed_in")).credits.value!.plan!.allowance!;
      expect(
        allowanceLine(some),
        startsWith("3,000 of 5,000 credits left · resets "),
      );
      final upStore = await start("no_credit");
      final up = upStore.credits.value!.plan!.allowance!;
      expect(up.usedUp, isTrue);
      expect(allowanceLine(up), startsWith("Used up · resets "));
      final overStore = await start("plan_used_up");
      final over = overStore.credits.value!.plan!.allowance!;
      expect(over.usedUp, isTrue);
      expect(
        allowanceLine(over),
        startsWith(
          "Over by 1,234 credits, paid first from the next allowance · ",
        ),
      );
      final lapsed = await start("plan_lapsed");
      expect(lapsed.credits.value!.plan!.allowance, isNull);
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
        final credits = store.credits.value!;
        final state = credits.payment?.state ?? credits.portal;
        if (shown.isEmpty || shown.last != state) shown.add(state);
      }

      store.credits.addListener(show);
      store.dispatch(intent);
      await until(() => done(store.credits.value!));
      store.credits.removeListener(show);
      return shown;
    }

    /// The fake in `scenario`, as it [send]s `intent`.
    Future<(ClientStore, List<Object?>)> pay(
      String scenario,
      Intent intent,
      bool Function(CreditsView credits) done,
    ) async {
      final store = startFake(scenario);
      await until(() => store.credits.value != null);
      return (store, await send(store, intent, done));
    }

    bool settled(CreditsView credits) => switch (credits.payment?.state) {
      PaidPaymentState() ||
      FailedPaymentState() ||
      ExpiredPaymentState() => true,
      _ => false,
    };

    test("pays for the plan on Stripe's page", () async {
      final (store, shown) = await pay(
        "checkout_paid",
        const PlanCheckoutIntent(method: PayMethod.card),
        settled,
      );
      expect(shown.first, const StartingPaymentState());
      final ready = shown.whereType<ReadyPaymentState>().single;
      expect(ready.url, startsWith("https://checkout.invalid/pay/"));
      final credits = store.credits.value!;
      expect(credits.payment!.price, r"$25");
      expect(credits.payment!.state, isA<PaidPaymentState>());
      expect(
        paidWords(credits.payment!),
        matches(RegExp(r"^Paid\. The plan is paid until \w{3} \d+")),
      );

      // Done, the plan is active, credits may be added, and the months free
      // with a first payment are spent.
      store.dispatch(const DismissPaymentIntent());
      await until(() => store.credits.value!.payment == null);
      expect(store.credits.value!.plan!.state, PlanState.active);
      expect(store.credits.value!.can.topUpBy.contains(PayMethod.card), isTrue);
      expect(store.credits.value!.offer.planFreeMonths, 0);
    });

    test("adds credits on Stripe's page, once the plan is paid", () async {
      final (store, _) = await pay(
        "checkout_paid",
        const PlanCheckoutIntent(method: PayMethod.card),
        settled,
      );
      store.dispatch(const DismissPaymentIntent());
      await until(() => store.credits.value!.payment == null);
      final before = store.credits.value!.balanceMicro;

      const topUp = TopUpIntent(cents: 2500, method: PayMethod.card);
      final shown = await send(store, topUp, settled);
      final ready = shown.whereType<ReadyPaymentState>().single;
      expect(ready.url, startsWith("https://checkout.invalid/pay/"));
      final credits = store.credits.value!;
      expect(credits.payment!.buys, topUpCreditWords(cents: 2500));
      expect(paidWords(credits.payment!), "Paid. 25,000 credits added.");
      expect(credits.balanceMicro - before, 25000000);
    });

    test("refuses a top-up out of range at once", () async {
      final (store, shown) = await pay(
        "signed_in",
        const TopUpIntent(cents: 1, method: PayMethod.card),
        settled,
      );
      expect(shown, hasLength(1));
      final state = store.credits.value!.payment!.state;
      expect(
        (state as FailedPaymentState).error.message,
        r"You can buy from $10 to $1,000 at once.",
      );
    });

    test("says why a payment failed", () async {
      final (store, shown) = await pay(
        "checkout_fails",
        const PlanCheckoutIntent(method: PayMethod.card),
        settled,
      );
      expect(shown.whereType<ReadyPaymentState>(), hasLength(1));
      final state = store.credits.value!.payment!.state;
      expect(state, isA<FailedPaymentState>());
      expect((state as FailedPaymentState).error.message, isNotEmpty);
    });

    test("says a page expired unpaid", () async {
      final (store, _) = await pay(
        "checkout_expires",
        const PlanCheckoutIntent(method: PayMethod.card),
        settled,
      );
      expect(store.credits.value!.payment!.state, const ExpiredPaymentState());
    });

    test("refuses a checkout while a card renews the plan", () async {
      final (store, _) = await pay(
        "signed_in",
        const PlanCheckoutIntent(method: PayMethod.card),
        settled,
      );
      final credits = store.credits.value!;
      expect(
        (credits.payment!.state as FailedPaymentState).error.message,
        "Your plan already renews on Stripe. Manage it there.",
      );
      expect(credits.can.plan, PlanAction.manage);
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
      await until(() => store.credits.value!.portal == null);
    });
  });

  group("paying by wallet or invoice", () {
    test("offers the plan by each method it may be paid by", () {
      final from = (
        "Start the plan from wallet",
        const PlanCheckoutIntent(method: PayMethod.wallet),
        null,
      );
      final both = [PayMethod.card, PayMethod.wallet];
      final start = credits(can: PlanAction.start, planBy: both);
      expect(planBlock(start, now: now).buttons.map((b) => b.label), [
        "Start the plan",
        from.$1,
      ]);
      expect(planBlock(start, now: now).buttons.last, (
        label: from.$1,
        intent: from.$2,
        note: from.$3,
      ));

      final back = ComebackView(
        months: 2,
        price: r"$50",
        paidUntil: dec4,
        breaksAt: dec4,
      );
      final lapsed = credits(
        plan: plan(PlanState.lapsed, renewsBy: null, comeback: back),
        can: PlanAction.comeBack,
        planBy: both,
      );
      expect(planBlock(lapsed, now: now).buttons.map((b) => b.label), [
        r"Pay $50",
        r"Pay $50 from wallet",
      ]);

      // A plan whose months last, with nothing to renew it.
      final paid = plan(PlanState.active, renewsBy: null);
      expectBlock(
        credits(plan: paid, can: PlanAction.addCard, planBy: both),
        ["Paid until Dec 4", terms],
        [
          (
            "Add a card",
            const PlanCheckoutIntent(method: PayMethod.card),
            "The plan ends then unless a card is added.",
          ),
          (
            "Renew from wallet",
            const PlanCheckoutIntent(method: PayMethod.wallet),
            "Nothing is charged now. The wallet pays for each month from "
                "Dec 4.",
          ),
        ],
      );

      // One the wallet renews, which a card may take over.
      final byWallet = plan(PlanState.active, renewsBy: RenewsBy.wallet);
      expectBlock(
        credits(
          plan: byWallet,
          can: PlanAction.addCard,
          planBy: const [PayMethod.card],
        ),
        ["Renews on Dec 4 from your wallet", terms],
        [
          (
            "Renew by card instead",
            const PlanCheckoutIntent(method: PayMethod.card),
            null,
          ),
          ("Stop renewal", const SetRenewalIntent(renews: false), null),
        ],
      );

      // One a card renews, which the wallet may take over.
      expectBlock(
        credits(plan: plan(PlanState.active), planBy: const [PayMethod.wallet]),
        ["Renews on Dec 4", terms],
        [
          ("Manage on Stripe", const OpenPortalIntent(), null),
          (
            "Renew from wallet instead",
            const PlanCheckoutIntent(method: PayMethod.wallet),
            "Nothing is charged now. The wallet pays for each month from "
                "Dec 4, and the renewal on Stripe ends.",
          ),
          ("Stop renewal", const SetRenewalIntent(renews: false), null),
        ],
      );
    });

    test("labels a top-up's button by its method", () {
      expect(topUpLabel(PayMethod.card, 2500), r"Pay $25");
      expect(topUpLabel(PayMethod.card, null), "Pay");
      expect(topUpLabel(PayMethod.wallet, 2500), "Pay from wallet");
      expect(topUpLabel(PayMethod.invoice, 2500), "Pay a Lightning invoice");
    });

    test("says sats, and how long an invoice has left", () {
      expect(satsWords(41234), "41,234 sats");
      expect(satsWords(1), "1 sats");
      final at = secs(now);
      expect(timeLeft(at + 605, now: now), "10:05");
      expect(timeLeft(at + 59, now: now), "0:59");
      expect(timeLeft(at - 3, now: now), "0:00");
    });
  });

  group("the renewal's control", () {
    final day = date_format.formatDay(dec4 * 1000);

    testWidgets("stops the renewal once confirmed, saying until when the "
        "plan runs", (tester) async {
      final t = await openPage(tester, credits(plan: plan(PlanState.active)));
      Future<void> tap(Finder finder) async {
        await tester.tap(finder);
        await tester.pumpAndSettle();
      }

      // Rarely wanted, it is a plain button.
      expect(find.widgetWithText(TextButton, "Stop renewal"), findsOneWidget);
      await tap(find.text("Stop renewal"));
      expect(find.text("Stop renewal?"), findsOneWidget);
      expect(find.text("The plan runs until $day, then ends."), findsOneWidget);
      await tap(find.text("Cancel"));
      expect(find.byType(AlertDialog), findsNothing);
      expect(t.dispatched, isEmpty);

      await tap(find.text("Stop renewal"));
      await tap(find.widgetWithText(FilledButton, "Stop renewal"));
      expect(t.dispatched, const [SetRenewalIntent(renews: false)]);
    });

    testWidgets("resumes the renewal at once", (tester) async {
      final ends = plan(
        PlanState.active,
        renewsBy: null,
        renewal: PlanRenewal.ends,
      );
      final t = await openPage(tester, credits(plan: ends));
      expect(find.text("Ends on $day"), findsOneWidget);
      await tester.tap(find.text("Resume renewal"));
      await tester.pump();
      expect(find.byType(AlertDialog), findsNothing);
      expect(t.dispatched, const [SetRenewalIntent(renews: true)]);
    });

    testWidgets("says how to pay when nothing can resume it, on the fake", (
      tester,
    ) async {
      final store = (await tester.runAsync(() async {
        final store = startFake("resume_refused");
        await until(() => store.readCredit != null);
        return store;
      }))!;
      final errors = <ErrorView>[];
      final listening = store.errors.listen(errors.add);
      addTearDown(listening.cancel);
      tester.view.physicalSize =
          const Size(1280, 2400) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      await tester.pumpWidget(LexeBotApp(store: store));
      await untilShown(tester, find.byType(CreditsLabel));
      await tester.tap(
        find.descendant(
          of: find.byType(CreditsLabel),
          matching: find.byType(Text),
        ),
      );
      await tester.pump(const Duration(seconds: 1));

      await tester.tap(find.text("Resume renewal"));
      const refused =
          "Nothing can renew the plan now. To keep it, set up a way to pay "
          "below.";
      await untilShown(tester, find.text(refused));
      // The plan says it in place, and offers payments, not the renewal.
      expect(find.text("Resume renewal"), findsNothing);
      expect(find.byType(SnackBar), findsNothing);
      expect(errors, isEmpty);
      await untilShown(tester, find.textContaining(RegExp("^Paid until ")));
    });

    group("a refused resume", () {
      const refusedLine =
          "Nothing can renew the plan now. To keep it, set up a way to pay "
          "below.";
      const refusal = ErrorUpdate(
        error: ErrorView(
          kind: ErrorKind.nothingToResume,
          message: "Nothing can renew this plan",
        ),
      );
      final ends = plan(
        PlanState.active,
        renewsBy: null,
        renewal: PlanRenewal.ends,
      );
      final lapses = plan(PlanState.active, renewsBy: null);

      /// The page on a plan whose resume was refused, read again since.
      Future<TestStore> refuse(WidgetTester tester) async {
        final t = await openPage(tester, credits(plan: ends));
        await tester.tap(find.text("Resume renewal"));
        t.apply(refusal);
        t.apply(CreditsUpdate(credits: credits(plan: lapses)));
        await tester.pump();
        expect(find.text(refusedLine), findsOneWidget);
        return t;
      }

      testWidgets("ends once the plan renews", (tester) async {
        final t = await refuse(tester);
        t.apply(CreditsUpdate(credits: credits(plan: plan(PlanState.active))));
        await tester.pump();
        expect(find.text(refusedLine), findsNothing);
        expect(find.text("Stop renewal"), findsOneWidget);

        // Stopped again, nothing was refused this time.
        t.apply(CreditsUpdate(credits: credits(plan: ends)));
        await tester.pump();
        expect(find.text(refusedLine), findsNothing);
        expect(find.text("Resume renewal"), findsOneWidget);
      });

      testWidgets("ends once something can renew the plan", (tester) async {
        final t = await refuse(tester);
        t.apply(CreditsUpdate(credits: credits(plan: ends)));
        await tester.pump();
        expect(find.text(refusedLine), findsNothing);
        expect(find.text("Resume renewal"), findsOneWidget);
      });

      testWidgets("after the page closes is a notice", (tester) async {
        final t = await refuse(tester);
        final errors = <ErrorView>[];
        final listening = t.store.errors.listen(errors.add);
        addTearDown(listening.cancel);
        await tester.pumpWidget(const SizedBox.shrink());
        t.apply(refusal);
        await tester.pump();
        expect(errors.map((error) => error.kind), [ErrorKind.nothingToResume]);
      });
    });
  });

  group("a payment's panel", () {
    late RecordingLauncher launcher;
    setUp(() {
      launcher = RecordingLauncher();
      UrlLauncherPlatform.instance = launcher;
    });

    /// Shows `credits` on the open page.
    Future<void> show(
      WidgetTester tester,
      TestStore t,
      CreditsView credits,
    ) async {
      t.apply(CreditsUpdate(credits: credits));
      await tester.pump();
    }

    Future<void> tap(WidgetTester tester, String label) async {
      await tester.tap(find.text(label));
      await tester.pump();
    }

    PaymentView paying(
      PaymentState state, {
      PaymentPurpose purpose = PaymentPurpose.topUp,
      PayMethod method = PayMethod.wallet,
      String? price = r"$25",
      int? sats,
    }) => PaymentView(
      purpose: purpose,
      method: method,
      price: price,
      months: purpose == PaymentPurpose.plan && price != null ? 1 : null,
      buys: purpose == PaymentPurpose.topUp ? "25,000 credits" : null,
      sats: sats,
      state: state,
    );

    final active = plan(PlanState.active);
    const methods = [PayMethod.card, PayMethod.wallet, PayMethod.invoice];

    testWidgets("charges a wallet, and waits for its answer", (tester) async {
      final charging = paying(
        const ChargingPaymentState(),
        purpose: PaymentPurpose.plan,
      );
      final t = await openPage(
        tester,
        credits(can: PlanAction.start, payment: charging),
      );
      expect(find.text("Charging your wallet…"), findsOneWidget);
      expect(find.text("This updates when the wallet answers."), findsOne);
      expect(find.textContaining("sats"), findsNothing);
      expect(find.text("Start the plan"), findsNothing);
      expect(find.text("Close"), findsNothing);

      // Its cost in sats, once the server says it.
      final priced = paying(
        const ChargingPaymentState(),
        purpose: PaymentPurpose.plan,
        sats: 41234,
      );
      await show(tester, t, credits(can: PlanAction.start, payment: priced));
      expect(find.text("41,234 sats"), findsOneWidget);
    });

    testWidgets("says a charge may have gone through, and checks it", (
      tester,
    ) async {
      const unsure =
          "lexe.bot didn't answer, so this charge may or may not have gone "
          "through. Checking again never charges twice.";
      const stays = "This stays until your credit can be read again.";
      final t = await openPage(
        tester,
        credits(
          plan: active,
          payment: paying(const UnconfirmedPaymentState(cantCheck: false)),
        ),
      );
      expect(find.text(unsure), findsOneWidget);
      expect(find.text(stays), findsNothing);
      await tap(tester, "Check again");
      await tap(tester, "Close");
      expect(t.dispatched, const [
        CheckPaymentIntent(),
        DismissPaymentIntent(),
      ]);

      await show(
        tester,
        t,
        credits(
          plan: active,
          payment: paying(const UnconfirmedPaymentState(cantCheck: true)),
        ),
      );
      expect(find.text(unsure), findsOneWidget);
      expect(find.text(stays), findsOneWidget);
    });

    testWidgets("shows an invoice to pay, counted down", (tester) async {
      String? copied;
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == "Clipboard.setData") {
            copied = (call.arguments as Map)["text"] as String;
          }
          return null;
        },
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.platform,
          null,
        ),
      );
      const bolt11 = "lnbc412340n1ptestonly";
      final expiresAt = secs(DateTime.now().add(const Duration(minutes: 10)));
      final invoice = paying(
        InvoicePaymentState(invoice: bolt11, sats: 41234, expiresAt: expiresAt),
        method: PayMethod.invoice,
        sats: 41234,
      );
      final t = await openPage(tester, credits(plan: active, payment: invoice));
      expect(find.byType(QrCode), findsOneWidget);
      expect(find.text(r"41,234 sats ($25)"), findsOneWidget);
      expect(find.text("Pay this from any Lightning wallet."), findsOneWidget);
      // Centered, as a code to scan, with its words and buttons.
      final middle = tester.getCenter(find.byType(QrCode)).dx;
      for (final finder in [
        find.text(r"41,234 sats ($25)"),
        find.textContaining("Expires in "),
        find.ancestor(
          of: find.text("Copy invoice"),
          matching: find.byType(Wrap),
        ),
      ]) {
        expect(tester.getCenter(finder.first).dx, middle);
      }
      expect(middle, 400);

      // It counts down by the second.
      String left() =>
          tester.widget<Text>(find.textContaining("Expires in ")).data!;
      expect(left(), matches(r"^Expires in (10:00|9:5\d)$"));
      final before = left();
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 1100)),
      );
      await tester.pump(const Duration(seconds: 1));
      expect(left(), isNot(before));

      await tap(tester, "Copy invoice");
      expect(copied, bolt11);
      await tap(tester, "Open in wallet");
      expect(launcher.opened, ["lightning:$bolt11"]);
      await tap(tester, "Close");
      expect(t.dispatched, const [DismissPaymentIntent()]);
    });

    testWidgets("says how each payment expired", (tester) async {
      final t = await openPage(tester, credits(plan: active, topUpBy: methods));
      for (final (method, line) in [
        (PayMethod.invoice, "This invoice expired unpaid."),
        (PayMethod.wallet, "This charge expired unpaid."),
        (PayMethod.card, "The payment page expired. Nothing was charged."),
      ]) {
        final expired = paying(const ExpiredPaymentState(), method: method);
        await show(
          tester,
          t,
          credits(plan: active, topUpBy: methods, payment: expired),
        );
        expect(find.text(line), findsOneWidget, reason: "$method");
      }
    });

    testWidgets("pays a top-up by each method, and asks for a new invoice "
        "once one expired", (tester) async {
      final ready = credits(plan: active, topUpBy: methods);
      final t = await openPage(tester, ready);
      await tap(tester, "Add credits");
      for (final label in [
        r"Pay $25",
        "Pay from wallet",
        "Pay a Lightning invoice",
      ]) {
        expect(find.text(label), findsOneWidget);
      }
      await tap(tester, "Pay from wallet");
      await tap(tester, "Add credits");
      await tap(tester, "Pay a Lightning invoice");
      const byInvoice = TopUpIntent(cents: 2500, method: PayMethod.invoice);
      expect(t.dispatched, const [
        TopUpIntent(cents: 2500, method: PayMethod.wallet),
        byInvoice,
      ]);

      // An invoice that expired gives way to a new one.
      final expired = paying(
        const ExpiredPaymentState(),
        method: PayMethod.invoice,
      );
      await show(
        tester,
        t,
        credits(plan: active, topUpBy: methods, payment: expired),
      );
      expect(find.text("This invoice expired unpaid."), findsOneWidget);
      expect(find.textContaining("payment page"), findsNothing);
      t.dispatched.clear();
      await tap(tester, "New invoice");
      await tap(tester, "Close");
      expect(t.dispatched, const [byInvoice, DismissPaymentIntent()]);
    });

    testWidgets("offers the plan by each method, with each note", (
      tester,
    ) async {
      final t = await openPage(
        tester,
        credits(
          plan: plan(PlanState.active, renewsBy: null),
          can: PlanAction.addCard,
          planBy: const [PayMethod.card, PayMethod.wallet],
        ),
      );
      for (final (label: _, intent: _, :note) in planBlock(
        t.store.credits.value!,
      ).buttons) {
        expect(find.text(note!), findsOneWidget);
      }
      await tap(tester, "Renew from wallet");
      await tap(tester, "Add a card");
      expect(t.dispatched, const [
        PlanCheckoutIntent(method: PayMethod.wallet),
        PlanCheckoutIntent(method: PayMethod.card),
      ]);
    });

    testWidgets("offers the plan across the card, the first way to pay "
        "filled, and says its price as one", (tester) async {
      final semantics = tester.ensureSemantics();
      final t = await openPage(
        tester,
        credits(
          can: PlanAction.start,
          planBy: const [PayMethod.card, PayMethod.wallet],
        ),
      );
      final card = find.widgetWithText(FilledButton, "Start the plan");
      final wallet = find.widgetWithText(
        OutlinedButton,
        "Start the plan from wallet",
      );
      expect(tester.getSize(card).width, greaterThan(700));
      expect(tester.getSize(wallet).width, tester.getSize(card).width);

      // Its price is said as one, and its check marks not at all.
      expect(
        tester.getSemantics(find.text(r"$25 a month", findRichText: true)),
        matchesSemantics(
          label: [r"$25 a month", "Cancel any time.", ...includes].join("\n"),
        ),
      );

      await tap(tester, "Start the plan from wallet");
      await tap(tester, "Start the plan");
      expect(t.dispatched, const [
        PlanCheckoutIntent(method: PayMethod.wallet),
        PlanCheckoutIntent(method: PayMethod.card),
      ]);
      semantics.dispose();
    });

    testWidgets("an active or lapsed plan keeps its outlined buttons", (
      tester,
    ) async {
      final back = ComebackView(
        months: 2,
        price: r"$50",
        paidUntil: dec4,
        breaksAt: dec4,
      );
      await openPage(
        tester,
        credits(
          plan: plan(PlanState.lapsed, renewsBy: null, comeback: back),
          can: PlanAction.comeBack,
        ),
      );
      expect(find.widgetWithText(OutlinedButton, r"Pay $50"), findsOneWidget);
      expect(find.byType(FilledButton), findsNothing);
      expect(find.text("Cancel any time."), findsNothing);
    });

    testWidgets("waits for Stripe's page beside what may be done about it, "
        "for each payment by card", (tester) async {
      const ready = ReadyPaymentState(url: "https://pay", expiresAt: 0);
      final t = await openPage(tester, credits(plan: active));
      final cases = {
        "the plan": (
          credits(
            can: PlanAction.start,
            payment: paying(
              ready,
              purpose: PaymentPurpose.plan,
              method: PayMethod.card,
            ),
          ),
          "Continue on Stripe",
        ),
        "a card": (
          credits(
            plan: plan(PlanState.active, renewsBy: null),
            can: PlanAction.addCard,
            payment: paying(
              ready,
              purpose: PaymentPurpose.plan,
              method: PayMethod.card,
              price: null,
            ),
          ),
          "Add the card on Stripe",
        ),
        "a top-up": (
          credits(
            plan: active,
            payment: paying(ready, method: PayMethod.card),
          ),
          "Continue on Stripe",
        ),
      };
      for (final MapEntry(key: what, value: (credits, link)) in cases.entries) {
        await show(tester, t, credits);
        t.dispatched.clear();
        launcher.opened.clear();
        expect(find.widgetWithText(FilledButton, link), findsOne, reason: what);
        final waiting = find.text("Waiting for Stripe…");
        final check = find.widgetWithText(OutlinedButton, "Check for updates");
        final cancel = find.widgetWithText(TextButton, "Cancel");
        // The words and the buttons on one line, where there is room.
        expect(
          tester.getCenter(waiting).dy,
          moreOrLessEquals(tester.getCenter(check).dy, epsilon: 1),
          reason: what,
        );
        expect(
          tester.getCenter(cancel).dy,
          tester.getCenter(check).dy,
          reason: what,
        );

        await tap(tester, link);
        await tap(tester, "Check for updates");
        await tap(tester, "Cancel");
        expect(launcher.opened, ["https://pay"], reason: what);
        expect(t.dispatched, const [
          CheckPaymentIntent(),
          DismissPaymentIntent(),
        ], reason: what);
      }
    });

    testWidgets("puts the wait's buttons together on the next line where "
        "there is no room", (tester) async {
      const ready = ReadyPaymentState(url: "https://pay", expiresAt: 0);
      await openPage(
        tester,
        credits(
          can: PlanAction.start,
          payment: paying(
            ready,
            purpose: PaymentPurpose.plan,
            method: PayMethod.card,
          ),
        ),
      );
      // Room for the buttons together, but not for the words beside them, in
      // the test's font, whose letters are each as wide as they are tall.
      tester.view.physicalSize =
          const Size(500, 3000) * tester.view.devicePixelRatio;
      await tester.pump();
      final link = tester.getRect(
        find.widgetWithText(FilledButton, "Continue on Stripe"),
      );
      final waiting = tester.getRect(find.text("Waiting for Stripe…"));
      final check = tester.getRect(
        find.widgetWithText(OutlinedButton, "Check for updates"),
      );
      final cancel = tester.getRect(find.widgetWithText(TextButton, "Cancel"));
      expect(check.top, greaterThan(waiting.bottom));
      expect(cancel.center.dy, check.center.dy);
      expect(check.left, link.left);

      // A phone's width, with large text, wraps them in turn, and nothing
      // overflows.
      tester.view.physicalSize =
          const Size(320, 3000) * tester.view.devicePixelRatio;
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await tester.pump();
      expect(tester.takeException(), isNull);
    });

    testWidgets("keeps the portal's link, which only closes", (tester) async {
      final t = await openPage(
        tester,
        credits(
          plan: active,
          portal: const ReadyPortalView(url: "https://portal"),
        ),
      );
      expect(
        find.widgetWithText(FilledButton, "Manage on Stripe"),
        findsOneWidget,
      );
      expect(find.text("Waiting for Stripe…"), findsNothing);
      expect(find.text("Check for updates"), findsNothing);
      await tap(tester, "Manage on Stripe");
      await tap(tester, "Close");
      expect(launcher.opened, ["https://portal"]);
      expect(t.dispatched, const [DismissPaymentIntent()]);
    });
  });

  group("paying by wallet or invoice on the fake", () {
    /// Every payment state `scenario`'s fake shows, in order, as it sends
    /// `intent`, until the payment settles.
    Future<(ClientStore, List<PaymentState?>)> pay(
      String scenario,
      Intent intent,
    ) async {
      final store = startFake(scenario);
      await until(() => store.credits.value != null);
      final shown = <PaymentState?>[];
      void show() {
        final state = store.credits.value!.payment?.state;
        if (shown.isEmpty || shown.last != state) shown.add(state);
      }

      store.credits.addListener(show);
      store.dispatch(intent);
      await until(
        () => switch (store.credits.value!.payment?.state) {
          PaidPaymentState() ||
          FailedPaymentState() ||
          ExpiredPaymentState() => true,
          _ => false,
        },
      );
      store.credits.removeListener(show);
      return (store, shown);
    }

    List<String> labels(ClientStore store) =>
        planBlock(store.credits.value!).buttons.map((b) => b.label).toList();

    test("charges the wallet for the plan, which pays", () async {
      final before = startFake("wallet_charge_slow");
      await until(() => before.credits.value != null);
      expect(labels(before), ["Start the plan", "Start the plan from wallet"]);

      final (store, shown) = await pay(
        "wallet_charge_slow",
        const PlanCheckoutIntent(method: PayMethod.wallet),
      );
      expect(shown, contains(const ChargingPaymentState()));
      final payment = store.credits.value!.payment!;
      expect(payment.method, PayMethod.wallet);
      expect(
        paidWords(payment),
        matches(RegExp(r"^Paid\. The plan is paid until \w{3} \d+")),
      );
    });

    test("says why the wallet refused a charge", () async {
      final (store, shown) = await pay(
        "wallet_charge_fails",
        const PlanCheckoutIntent(method: PayMethod.wallet),
      );
      expect(shown, contains(const ChargingPaymentState()));
      final state = store.credits.value!.payment!.state;
      expect((state as FailedPaymentState).error.message, isNotEmpty);
    });

    test("shows an invoice until it is paid, or expires", () async {
      const topUp = TopUpIntent(cents: 2500, method: PayMethod.invoice);
      final (paid, shownPaid) = await pay("invoice_paid", topUp);
      final invoice = shownPaid.whereType<InvoicePaymentState>().single;
      expect(invoice.invoice, isNotEmpty);
      expect(invoice.sats, greaterThan(0));
      expect(
        paidWords(paid.credits.value!.payment!),
        "Paid. 25,000 credits added.",
      );

      final (expired, shownExpired) = await pay("invoice_expires", topUp);
      expect(shownExpired.whereType<InvoicePaymentState>(), hasLength(1));
      final payment = expired.credits.value!.payment!;
      expect(payment.state, const ExpiredPaymentState());
      expect(payment.method, PayMethod.invoice);
    });

    test("says a wallet renews the plan, which a card may take over", () async {
      final store = startFake("wallet_connected");
      await until(() => store.credits.value != null);
      final (:lines, offer: _, buttons: _, onWeb: _) = planBlock(
        store.credits.value!,
      );
      expect(lines.first, matches("^Renews on $fakeDay from your wallet\$"));
      expect(labels(store), ["Renew by card instead", "Stop renewal"]);
    });

    test("offers to renew from a wallet once it connects", () async {
      final store = startFake("signed_in");
      await until(() => store.credits.value != null);
      expect(labels(store), ["Manage on Stripe", "Stop renewal"]);
      store.dispatch(const ConnectLexeIntent());
      await until(() => store.credits.value!.wallet != null);
      expect(labels(store), [
        "Manage on Stripe",
        "Renew from wallet instead",
        "Stop renewal",
      ]);
    });
  });
}
