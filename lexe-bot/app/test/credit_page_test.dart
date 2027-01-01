// The credit page: what it says first, its Plan panel with the extra
// credits, its Payment methods panel, a payment's panel, the history, and
// where a payment or a wallet's flow shows and what follows it, from
// hand-made views, as the web's `PlanPanel.test.ts`, `ExtraCredits.test.ts`,
// `MethodsPanel.test.ts`, `PaymentPanel.test.ts` and `places.test.ts` have
// them. Where the app takes no payment, as on iOS, `pay_on_web_test.dart`.

import 'dart:ui' show Tristate;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AddCardIntent,
        AllowanceView,
        BuyCreditsIntent,
        CardPayWith,
        CardView,
        ChargingPaymentState,
        ChatSummary,
        ChatsUpdate,
        CheckPaymentIntent,
        ComebackView,
        ConnectState,
        ConnectView,
        ConnectWalletIntent,
        ConnectedConnectState,
        ConnectingSyncState,
        CreditEntryView,
        CreditHistoryUpdate,
        CreditHistoryView,
        CreditKind,
        CreditsChange,
        CreditsSummary,
        CreditsUpdate,
        CreditsView,
        DismissConnectIntent,
        DismissPaymentIntent,
        EndedCreditsPlan,
        EndedPlanStanding,
        ErrorKind,
        ErrorView,
        ExpiredPaymentState,
        ExpiredWalletStanding,
        FailedPaymentState,
        FreeView,
        InvoicePayWith,
        InvoicePaymentState,
        LexeConnectBy,
        LexeConnectHow,
        LiveSyncState,
        ModelPriceView,
        ModelView,
        ModelsUpdate,
        MoreCreditsIntent,
        NwcConnectHow,
        NwcWallet,
        OpenPortalIntent,
        OutCreditsStanding,
        PaidPaymentState,
        PayMethod,
        PayPlanIntent,
        PaymentPurpose,
        PaymentState,
        PaymentView,
        PlanFailureView,
        PlanMethodCreditsChange,
        PlanView,
        PriceView,
        PrivacyLevelView,
        ReadOnlyWalletStanding,
        ReadyPaymentState,
        ReadyPortalView,
        RemoveWalletCreditsChange,
        RemoveWalletIntent,
        RenewalCreditsChange,
        RenewsCreditsPlan,
        RetryPlanIntent,
        RetryingWalletStanding,
        RevokedWalletStanding,
        SessionUpdate,
        SetPlanMethodIntent,
        SetRenewalIntent,
        SignedOutSessionView,
        StartingConnectState,
        StartingPaymentState,
        UnconfirmedPaymentState,
        UnknownPlanStanding,
        WalletKind,
        WalletPayWith,
        WalletView,
        WhyOut,
        dollarWords,
        topUpCreditWords;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show LogicalKeyboardKey, TextInputAction;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/credits.dart'
    show
        disconnectConfirm,
        endNow,
        expiredLine,
        extraAbout,
        failureWords,
        firstEntries,
        headline,
        invoiceAmount,
        kindsNote,
        methodHint,
        methodsOf,
        paidWords,
        restartHint,
        walletLines,
        walletSummary;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/places.dart' show Place, Places, placesOf;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/chats.dart' show CreditsLabel;
import 'package:lexe_bot/widget/methods.dart' show MethodsPanel;
import 'package:lexe_bot/widget/plan.dart' show ExtraCredits, PlanPanel;
import 'package:lexe_bot/widget/qr.dart' show QrCode;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'credit_views.dart';
import 'credits_simple_test.dart' show creditSummary;
import 'fixtures.dart'
    show RecordingLauncher, TestStore, chatSummary, copies, syncing;

/// Today's date `days` from now, at noon in the local zone, in unix
/// seconds.
int day(int days) {
  final today = DateTime.now();
  return DateTime(
        today.year,
        today.month,
        today.day + days,
        12,
      ).millisecondsSinceEpoch ~/
      1000;
}

/// When the plan is paid until in the tests: a month from now.
final until = day(30);

/// Day `at`, as a line names it.
String dayOf(int at) => date_format.formatDayOnOneLine(at * 1000);

/// No plan, with a card or a wallet to add, as the rest says.
CreditsView noPlan({
  CardView? card,
  List<WalletView> wallets = const [],
  WalletPayWith? planWith,
  PaymentView? payment,
}) => creditsView(
  null,
  card: card,
  wallets: wallets,
  planWith: planWith,
  connectWallet: true,
  addCard: card == null,
  payment: payment,
);

/// `plan`, paid for by Alby Hub, with Coinos and a Visa; a card may be added
/// once none is saved.
CreditsView subscribed(
  PlanView? plan, {
  CardView? card = visa,
  List<WalletView>? wallets,
  WalletPayWith? planWith = const WalletPayWith(id: 1),
  PaymentView? payment,
  CreditsChange? changing,
  bool invoice = false,
  CardPayWith? topUpWith,
  ConnectView? connect,
  CreditsSummary? summary,
}) => creditsView(
  null,
  plan: plan,
  card: card,
  wallets: wallets ?? [walletView(1), walletView(2, name: "Coinos")],
  planWith: planWith,
  topUpWith: topUpWith,
  connectWallet: true,
  addCard: card == null,
  invoice: invoice,
  payment: payment,
  changing: changing,
  connect: connect,
  summary: summary,
);

/// A payment for `purpose`, charged to Alby Hub, but as the rest says.
PaymentView paying(
  PaymentState state, {
  PaymentPurpose purpose = PaymentPurpose.plan,
  PayMethod method = PayMethod.wallet,
  String? price = r"$25",
  int? sats,
  String? wallet = "Alby Hub",
}) => PaymentView(
  purpose: purpose,
  method: method,
  price: price,
  months: purpose == PaymentPurpose.plan ? 1 : null,
  buys: purpose == PaymentPurpose.topUp ? "25,000 credits" : null,
  sats: sats,
  state: state,
  wallet: wallet,
);

const failed = FailedPaymentState(
  error: ErrorView(kind: ErrorKind.other, message: "No budget"),
  why: "No budget",
);

/// A failed charge of Alby Hub, with no next try.
final failure = PlanFailureView(
  at: day(-1),
  wallet: "Alby Hub",
  price: r"$25",
  why: "No budget",
);

/// The page over `credits`, 800 wide and tall enough to build all of it, as
/// in a dialog if `inDialog`, and what it sends from now.
Future<TestStore> openPage(
  WidgetTester tester,
  CreditsView credits, {
  Size size = const Size(800, 3000),
  bool inDialog = false,
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()
    ..signIn()
    ..apply(CreditsUpdate(credits: credits));
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: CreditsPage(store: t.store, inDialog: inDialog),
    ),
  );
  t.dispatched.clear();
  return t;
}

/// Shows `credits` on the open page.
Future<void> show(WidgetTester tester, TestStore t, CreditsView credits) async {
  t.apply(CreditsUpdate(credits: credits));
  await tester.pump();
}

Future<void> tap(WidgetTester tester, String label) async {
  await tester.tap(find.text(label));
  await tester.pump();
}

/// The open chooser's rows, by key.
List<String> rows(WidgetTester tester) => [
  for (final radio in tester.widgetList<Radio<String>>(
    find.byType(Radio<String>),
  ))
    radio.value,
];

/// The open chooser's pick.
String? picked(WidgetTester tester) => tester
    .widget<RadioGroup<String>>(find.byType(RadioGroup<String>))
    .groupValue;

final chooser = find.byType(RadioGroup<String>);

/// Picks the open chooser's row named `name`.
Future<void> pick(WidgetTester tester, String name) async {
  await tester.tap(find.descendant(of: chooser, matching: find.text(name)));
  await tester.pump();
}

/// `text` within `widget`.
Finder within(Type widget, String text) =>
    find.descendant(of: find.byType(widget), matching: find.text(text));

/// Presses the button labelled `label` by the keyboard, which it then holds.
Future<void> press(WidgetTester tester, String label) async {
  Focus.of(tester.element(find.text(label))).requestFocus();
  await tester.pump();
  await tester.sendKeyEvent(LogicalKeyboardKey.enter);
  await tester.pump();
}

/// Whether what `finder` finds is in what holds focus.
bool focused(WidgetTester tester, Finder finder) =>
    Focus.of(tester.element(finder)).hasPrimaryFocus;

/// The renewal's switch.
Switch toggle(WidgetTester tester) =>
    tester.widget<Switch>(find.byType(Switch));

/// Whether the button labelled `label` can be pressed.
bool enabled(WidgetTester tester, String label) => tester
    .widget<ButtonStyleButton>(
      find.ancestor(
        of: find.text(label),
        matching: find.bySubtype<ButtonStyleButton>(),
      ),
    )
    .enabled;

CreditEntryView entry(CreditKind kind) => CreditEntryView(
  kind: kind,
  at: day(-2),
  day: false,
  micro: -1,
  amount: "−1 credit",
);

void main() {
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  group("the credit page", () {
    testWidgets("shows the plan, methods, model prices and activity", (
      tester,
    ) async {
      final allowance = AllowanceView(
        size: "5,000",
        left: "3,515",
        percentUsed: 29,
        usedUp: false,
        resetsAt: day(2),
      );
      final t = await openPage(
        tester,
        creditsView(
          null,
          plan: activePlan(until, allowance: allowance),
          summary: creditSummary(
            plan: RenewsCreditsPlan(at: until),
            saved: 12345,
          ),
          card: visa,
          planWith: const CardPayWith(),
          addCard: false,
        ),
      );
      expect(find.text("Model prices"), findsNothing);
      t
        ..apply(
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
                level: PrivacyLevelView.tee,
              ),
            ],
          ),
        )
        ..apply(
          CreditHistoryUpdate(
            history: CreditHistoryView(
              entries: [entry(CreditKind.compute)],
              more: false,
              loading: false,
            ),
          ),
        );
      await tester.pump();

      for (final section in [
        "Manage plan",
        "Payment methods",
        "Model prices",
        "Activity",
      ]) {
        await tap(tester, section);
      }

      // Top to bottom in this order.
      final said = [
        "Weekly credits",
        "3,515 of 5,000 left",
        "Extra credits",
        "Manage plan",
        r"The plan is $25 a month, and includes 5,000 weekly credits.",
        "Payment method",
        "Renew automatically",
        "Payment methods",
        "Card, through Stripe",
        "Model prices",
        worthWords,
        "Models are priced in credits.",
        "Activity",
        kindsNote(offerView.searchPrice),
        "Cloud's computer",
      ];
      final tops = [
        for (final text in said) tester.getTopLeft(find.text(text).first).dy,
      ];
      expect(tops, [...tops]..sort());
    });

    testWidgets("shows the history's first few entries, then the page read, "
        "then reads the next", (tester) async {
      final t = await openPage(tester, subscribed(activePlan(until)));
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
      final rows = find.text("Cloud's computer");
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
      final t = await openPage(tester, subscribed(activePlan(until)));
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
      expect(find.text("Cloud's computer"), findsNWidgets(firstEntries));
      expect(find.text("Load more"), findsNothing);
    });
  });

  testWidgets(
    "the Chats footer only shows the Credits link",
    (tester) async {
      final credits = ValueNotifier<CreditsView?>(creditsView(WhyOut.usedUp));
      addTearDown(credits.dispose);
      var opened = false;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: CreditsLabel(credits: credits, onTap: () => opened = true),
          ),
        ),
      );
      expect(find.text("Credits"), findsOne);
      expect(find.text("Out of credits"), findsNothing);
      final link = find.widgetWithText(TextButton, "Credits");
      final height = tester.getSize(link).height;
      if (defaultTargetPlatform == TargetPlatform.macOS) {
        expect(height, 34);
      } else {
        expect(height, greaterThanOrEqualTo(44));
      }

      credits.value = creditsView(
        WhyOut.daySpent,
        free: freeView,
        summary: creditSummary(
          left: 0,
          standing: const OutCreditsStanding(why: WhyOut.daySpent),
          dailyCredits: 0,
        ),
      );
      await tester.pump();
      expect(find.text("Out of credits"), findsNothing);
      expect(find.textContaining("free credits"), findsNothing);
      await tester.tap(find.text("Credits"));
      expect(opened, isTrue);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.iOS,
      TargetPlatform.android,
      TargetPlatform.macOS,
    }),
  );

  group("a plan Lexe gave", () {
    /// A plan Lexe gave that ends `days` from today.
    PlanView endsIn(int days) =>
        activePlan(day(days), renews: false, free: true);

    /// The app, wide, with `chats`, on a free plan of `plan`.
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
        ..apply(CreditsUpdate(credits: creditsView(null, plan: plan)));
      await tester.pumpWidget(LexeBotApp(store: t.store));
      await tester.pump();
      return t;
    }

    testWidgets("says it is free by a new chat's greeting, until the account "
        "has a chat", (tester) async {
      final t = await pumpWide(tester, const [], endsIn(30));
      final free = find.textContaining(
        RegExp(r"^lexe\.bot is free for you until "),
      );
      expect(free, findsOneWidget);

      t.apply(ChatsUpdate(chats: [chatSummary("a", "Look at my notes")]));
      await tester.pump();
      expect(free, findsNothing);

      // A paid month says nothing of it.
      t
        ..apply(const ChatsUpdate(chats: []))
        ..apply(CreditsUpdate(credits: subscribed(activePlan(until))));
      await tester.pump();
      expect(free, findsNothing);
      expect(find.text("What should we do?"), findsOneWidget);
    });

    testWidgets("waits, quiet, for a first sync to list the chats", (
      tester,
    ) async {
      tester.view.physicalSize =
          const Size(1280, 800) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      final t = TestStore()
        ..signIn()
        ..apply(syncing(const ConnectingSyncState(), firstSync: true))
        ..apply(const ChatsUpdate(chats: []))
        ..apply(CreditsUpdate(credits: creditsView(null, plan: endsIn(30))));
      await tester.pumpWidget(LexeBotApp(store: t.store));
      await tester.pump();
      final free = find.textContaining(RegExp(r"^lexe\.bot is free for you"));
      expect(find.text("What should we do?"), findsNothing);
      expect(free, findsNothing);

      t.apply(syncing(const LiveSyncState()));
      await tester.pump();
      expect(find.text("What should we do?"), findsOneWidget);
      expect(free, findsOneWidget);
    });

    testWidgets("leaves the free plan ending out of the Chats footer", (
      tester,
    ) async {
      await pumpWide(tester, [chatSummary("a", "Look at my notes")], endsIn(3));
      expect(find.textContaining("Your free plan ends"), findsNothing);
      await tester.tap(within(CreditsLabel, "Credits"));
      await tester.pumpAndSettle();
      expect(find.byType(CreditsPage), findsOne);
    });

    testWidgets("says so by a new chat's greeting in place of saying it is "
        "free", (tester) async {
      final t = await pumpWide(tester, const [], endsIn(8));
      final free = find.textContaining(RegExp(r"^lexe\.bot is free for you"));
      final ending = find.textContaining(RegExp(r"^Your free plan ends "));
      expect(free, findsOneWidget);
      expect(ending, findsNothing);

      t.apply(CreditsUpdate(credits: creditsView(null, plan: endsIn(3))));
      await tester.pump();
      expect(free, findsNothing);
      expect(ending, findsOne);
      expect(find.byType(CreditsLabel), findsOneWidget);
    });
  });

  group("the plan's panel", () {
    testWidgets("offers the plan, and starts it by the way picked", (
      tester,
    ) async {
      final t = await openPage(tester, noPlan());
      for (final line in [
        "Cancel any time.",
        "Your own cloud computer, storage included",
        "5,000 credits each week. We use these credits before your "
            "extra credits. Unused weekly credits don't roll over.",
      ]) {
        expect(find.text(line), findsOneWidget);
      }
      await tap(tester, "Start the plan");
      expect(rows(tester), ["new_card", "connect"]);
      expect(picked(tester), "new_card");
      await tap(tester, "Continue to Stripe");
      expect(t.dispatched, const [PayPlanIntent(by: CardPayWith())]);

      // Its payment shows in the buttons' place, and Stripe's page opens
      // once it comes.
      const url = "https://checkout.invalid/pay/1";
      final ready = paying(
        const ReadyPaymentState(url: url, expiresAt: 0),
        method: PayMethod.card,
        wallet: null,
      );
      await show(tester, t, noPlan(payment: ready));
      expect(launcher.opened, [url]);
      expect(find.text("Continue on Stripe"), findsOneWidget);
      expect(find.text("Continue to Stripe"), findsNothing);
    });

    testWidgets("offers no way to start with nothing to pay by", (
      tester,
    ) async {
      await openPage(tester, creditsView(null, addCard: false));
      expect(find.text("Cancel any time."), findsOneWidget);
      expect(find.text("Start the plan"), findsNothing);
    });

    testWidgets("says why a payment failed over the chooser's buttons", (
      tester,
    ) async {
      final payment = paying(failed);
      final t = await openPage(tester, subscribed(null, payment: payment));
      final (:heading, :lines) = failureWords(payment);
      expect(heading, "Your \$25 payment from Alby Hub didn't go through.");
      expect(find.text(heading), findsOneWidget);
      expect(find.text(lines.single), findsOneWidget);
      // Picked as it was, to try again or pick another.
      expect(picked(tester), "wallet:1");
      expect(find.text(r"Pay $25 with Alby Hub"), findsOneWidget);
      await tap(tester, "Cancel");
      expect(t.dispatched, const [DismissPaymentIntent()]);
    });

    testWidgets("restarts an ended plan for its price", (tester) async {
      final ended = EndedPlanStanding(
        on_: day(-40),
        free: false,
        comeback: ComebackView(
          months: 1,
          price: r"$25",
          paidUntil: day(20),
          breaksAt: day(5),
        ),
      );
      final t = await openPage(
        tester,
        subscribed(
          planView(ended),
          summary: creditSummary(
            plan: EndedCreditsPlan(
              at: ended.on_,
              filesAt: ended.comeback.breaksAt,
            ),
          ),
        ),
      );
      await tap(tester, "Manage plan");
      expect(find.text("You turned off renewal."), findsOneWidget);
      await tap(tester, "Restart the plan");
      expect(find.text(restartHint(ended.comeback, offerView)), findsOneWidget);
      await tap(tester, r"Pay $25 with Alby Hub");
      expect(t.dispatched, const [PayPlanIntent(by: WalletPayWith(id: 1))]);
      expect(launcher.opened, isEmpty);
    });

    testWidgets("retries what is due, and says it was tried", (tester) async {
      final due = duePlan(day(-1), failure: failure);
      final t = await openPage(tester, subscribed(due));
      final said = [
        "Your \$25 payment from Alby Hub didn't go through.",
        "Reason: No budget",
        "We've stopped trying by ourselves.",
      ];
      for (final line in said) {
        expect(find.text(line), findsOneWidget);
      }
      await tap(tester, "Retry now");
      expect(t.dispatched, const [RetryPlanIntent()]);
      expect(launcher.opened, isEmpty);

      // Its payment shows in its place.
      await show(
        tester,
        t,
        subscribed(due, payment: paying(const ChargingPaymentState())),
      );
      expect(find.text("Charging your wallet…"), findsOneWidget);
      expect(find.text("Retry now"), findsNothing);

      // Refused, it goes, and the card says it was tried.
      await show(tester, t, subscribed(due, payment: paying(failed)));
      expect(t.dispatched.last, const DismissPaymentIntent());
      await show(tester, t, subscribed(due));
      expect(find.text("We tried just now."), findsOneWidget);
      expect(find.text("Retry now"), findsOneWidget);
    });

    testWidgets("pays what is due by the method picked", (tester) async {
      final t = await openPage(
        tester,
        subscribed(duePlan(day(-1), failure: failure)),
      );
      await tap(tester, "Change");
      expect(
        find.text(
          "The payment method you pick pays what is due now, and the "
          "months after.",
        ),
        findsOneWidget,
      );
      await pick(tester, "Visa ending in 4242");
      await tap(tester, "Continue to Stripe");
      expect(t.dispatched, const [PayPlanIntent(by: CardPayWith())]);
    });

    testWidgets("says a payment under way, while due, without a failure", (
      tester,
    ) async {
      final credits = subscribed(duePlan(day(-1)));
      await openPage(tester, credits);
      expect(headline(credits), startsWith("Renews on "));
      expect(find.text(headline(credits)), findsOneWidget);
      expect(find.text(r"Alby Hub is paying $25."), findsOneWidget);
      expect(find.textContaining("didn't go through"), findsNothing);
    });

    testWidgets("says a paused plan's payment hasn't gone through", (
      tester,
    ) async {
      await openPage(tester, subscribed(duePlan(day(-3), paused: true)));
      expect(find.text(r"Your $25 payment hasn't gone through."), findsOne);
    });

    testWidgets("changes the plan's method, saying it saves", (tester) async {
      final plan = activePlan(until);
      final credits = subscribed(
        plan,
        summary: creditSummary(plan: RenewsCreditsPlan(at: until)),
      );
      final t = await openPage(tester, credits);
      await tap(tester, "Manage plan");
      final changed = <String>[];
      final listening = placesOf(t.store).said.listen(changed.add);
      addTearDown(listening.cancel);
      expect(within(PlanPanel, "Alby Hub"), findsOneWidget);

      await tap(tester, "Change");
      expect(rows(tester), ["wallet:1", "wallet:2", "card", "connect"]);
      expect(picked(tester), "wallet:1");
      expect(find.text(methodHint(credits)), findsOneWidget);
      expect(
        methodHint(credits),
        "Nothing is charged now. The payment method you pick pays \$25 on "
        "${dayOf(until)}.",
      );

      // The same method changes nothing.
      await tap(tester, "Use Alby Hub");
      expect(t.dispatched, isEmpty);
      expect(chooser, findsNothing);

      await tap(tester, "Change");
      await pick(tester, "Coinos");
      await tap(tester, "Use Coinos");
      expect(t.dispatched, const [
        SetPlanMethodIntent(by: WalletPayWith(id: 2)),
      ]);
      await show(
        tester,
        t,
        subscribed(plan, changing: const PlanMethodCreditsChange()),
      );
      expect(find.text("Saving…"), findsOneWidget);
      expect(find.text("Use Coinos"), findsNothing);

      // Once it holds, it says so, and the chooser closes.
      await show(
        tester,
        t,
        subscribed(plan, planWith: const WalletPayWith(id: 2)),
      );
      await tester.pump();
      expect(changed, ["Payment method changed"]);
      expect(chooser, findsNothing);
    });

    testWidgets("keeps its chooser where a change of method didn't hold", (
      tester,
    ) async {
      final plan = activePlan(until);
      final t = await openPage(tester, subscribed(plan));
      final changed = <String>[];
      final listening = placesOf(t.store).said.listen(changed.add);
      addTearDown(listening.cancel);
      await tap(tester, "Change");
      await pick(tester, "Coinos");
      await tap(tester, "Use Coinos");
      await show(
        tester,
        t,
        subscribed(plan, changing: const PlanMethodCreditsChange()),
      );
      // Refused, the core's error says why.
      await show(tester, t, subscribed(plan));
      expect(changed, isEmpty);
      expect(chooser, findsOneWidget);
    });

    testWidgets("brings the chooser's radio into view as it takes focus", (
      tester,
    ) async {
      await openPage(
        tester,
        subscribed(activePlan(until)),
        size: const Size(390, 500),
      );
      // "Change" at the page's foot, so that its chooser opens below it.
      await Scrollable.ensureVisible(
        tester.element(find.text("Change")),
        alignment: 1,
      );
      await tester.pump();
      await press(tester, "Change");
      await tester.pumpAndSettle();
      final box =
          FocusManager.instance.primaryFocus!.context!.findRenderObject()!
              as RenderBox;
      final page = tester.getRect(find.byType(Scrollable).first);
      final radio = box.localToGlobal(Offset.zero) & box.size;
      expect(radio.top, greaterThanOrEqualTo(page.top));
      expect(radio.bottom, lessThanOrEqualTo(page.bottom));
    });

    testWidgets("saves a card on Stripe's page, without one saved", (
      tester,
    ) async {
      final t = await openPage(
        tester,
        subscribed(activePlan(until), card: null),
      );
      await tap(tester, "Change");
      await pick(tester, "Add a card");
      await tap(tester, "Continue to Stripe");
      expect(t.dispatched, const [SetPlanMethodIntent(by: CardPayWith())]);
    });

    testWidgets("says a change of method keeps renewal off, where it was", (
      tester,
    ) async {
      final credits = subscribed(activePlan(until, renews: false));
      await openPage(tester, credits);
      await tap(tester, "Change");
      expect(
        find.text("Nothing is charged now, and renewal stays off."),
        findsOneWidget,
      );
    });

    testWidgets("turns renewal off and on", (tester) async {
      final t = await openPage(
        tester,
        subscribed(
          activePlan(until),
          summary: creditSummary(plan: RenewsCreditsPlan(at: until)),
        ),
      );
      await tap(tester, "Manage plan");
      expect(
        find.text("Alby Hub pays \$25 on ${dayOf(until)}."),
        findsOneWidget,
      );
      expect(toggle(tester).value, isTrue);
      await tester.tap(find.byType(Switch));
      await tester.pump();
      expect(t.dispatched, const [SetRenewalIntent(renews: false)]);
      // It shows what the core says, not the tap.
      expect(toggle(tester).value, isTrue);

      await show(
        tester,
        t,
        subscribed(
          activePlan(until),
          changing: const RenewalCreditsChange(renews: false),
        ),
      );
      // It holds while the core changes it.
      await tester.tap(find.byType(Switch));
      await tester.pump();
      expect(t.dispatched, hasLength(1));

      final off = subscribed(activePlan(until, renews: false));
      await show(tester, t, off);
      expect(
        find.text(
          "The plan ends on ${dayOf(until)}. Your chats won't be deleted.",
        ),
        findsOneWidget,
      );
      await tester.tap(find.byType(Switch));
      await tester.pump();
      expect(t.dispatched.last, const SetRenewalIntent(renews: true));
      expect(find.byType(AlertDialog), findsNothing);
    });

    testWidgets("names the renewal's switch, and its state, to a screen "
        "reader", (tester) async {
      final semantics = tester.ensureSemantics();
      await openPage(tester, subscribed(activePlan(until)));
      final node = tester.getSemantics(find.byType(Switch));
      expect(node.label, contains("Renew automatically"));
      expect(node.flagsCollection.isToggled, Tristate.isTrue);
      semantics.dispose();
    });

    testWidgets("ends a due plan only once confirmed", (tester) async {
      final t = await openPage(
        tester,
        subscribed(duePlan(day(-1), failure: failure)),
      );
      await tester.tap(find.byType(Switch));
      await tester.pumpAndSettle();
      expect(find.text(endNow.title), findsOneWidget);
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();
      expect(t.dispatched, isEmpty);

      await tester.tap(find.byType(Switch));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, endNow.confirmLabel));
      await tester.pumpAndSettle();
      expect(t.dispatched, const [SetRenewalIntent(renews: false)]);
    });

    testWidgets("has nothing to renew it with but a method that can't pay", (
      tester,
    ) async {
      final revoked = walletView(
        1,
        standing: const RevokedWalletStanding(why: "Revoked"),
        pays: false,
      );
      await openPage(
        tester,
        subscribed(activePlan(until), card: null, wallets: [revoked]),
      );
      expect(find.text("Paid until ${dayOf(until)}"), findsOneWidget);
      expect(find.text("The connection was revoked"), findsOneWidget);
      expect(toggle(tester).onChanged, isNull);
    });

    testWidgets("says to update for a plan it can't read", (tester) async {
      await openPage(tester, subscribed(planView(const UnknownPlanStanding())));
      expect(find.text("Update lexe.bot to see the plan."), findsOneWidget);
      expect(find.text("Start the plan"), findsNothing);
      expect(find.byType(Switch), findsNothing);
    });

    testWidgets("gives focus back to the button that opened its chooser", (
      tester,
    ) async {
      await openPage(tester, noPlan());
      await tap(tester, "Start the plan");
      // The chooser takes focus, on its pick.
      final held = FocusManager.instance.primaryFocus;
      expect(held?.context?.widget, isA<Focus>());
      expect(
        find.ancestor(
          of: find.byWidgetPredicate(
            (widget) => widget is Focus && widget.focusNode == held,
          ),
          matching: find.byType(RadioGroup<String>),
        ),
        findsOneWidget,
      );
      await tap(tester, "Cancel");
      await tester.pump();
      expect(focused(tester, find.text("Start the plan")), isTrue);
    });

    testWidgets("keeps focus on its top once its button is gone", (
      tester,
    ) async {
      final t = await openPage(tester, noPlan(wallets: [walletView(1)]));
      await press(tester, "Start the plan");
      await press(tester, r"Pay $25 with Alby Hub");
      final paid = subscribed(activePlan(until));
      await show(tester, t, paid);
      placesOf(t.store).close(Place.plan);
      await tester.pump();
      await tester.pump();
      expect(focused(tester, find.text(headline(paid))), isTrue);
    });

    testWidgets("keeps focus on the switch as it changes", (tester) async {
      final t = await openPage(tester, subscribed(activePlan(until)));
      final thumb = find
          .descendant(
            of: find.byType(Switch),
            matching: find.byType(CustomPaint),
          )
          .first;
      Focus.of(tester.element(thumb)).requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pump();
      expect(t.dispatched, const [SetRenewalIntent(renews: false)]);
      const changing = RenewalCreditsChange(renews: false);
      for (final credits in [
        subscribed(activePlan(until), changing: changing),
        subscribed(activePlan(until, renews: false)),
      ]) {
        await show(tester, t, credits);
        await tester.pump();
        expect(focused(tester, thumb), isTrue);
      }
    });

    testWidgets('moves focus to the payment of "Retry now", and back', (
      tester,
    ) async {
      final due = duePlan(day(-1), failure: failure);
      final t = await openPage(tester, subscribed(due));
      for (var tries = 0; tries < 2; tries++) {
        await press(tester, "Retry now");
        await show(
          tester,
          t,
          subscribed(due, payment: paying(const ChargingPaymentState())),
        );
        await tester.pump();
        expect(focused(tester, find.text("Charging your wallet…")), isTrue);
        await show(tester, t, subscribed(due, payment: paying(failed)));
        await show(tester, t, subscribed(due));
        await tester.pump();
        expect(focused(tester, find.text("Retry now")), isTrue);
      }
    });
  });

  testWidgets("a dialog sets the page in from its edges further than a phone "
      "does, its bar's button too, and scrolls from the margins", (
    tester,
  ) async {
    Future<(double, double)> insets({required bool inDialog}) async {
      await openPage(tester, noPlan(), inDialog: inDialog);
      final page = tester.getRect(find.byType(CreditsPage));
      expect(tester.getSize(find.byType(ListView)).width, page.width);
      return (
        tester.getTopLeft(find.text("PLAN")).dx - page.left,
        tester.getTopLeft(find.byTooltip("Close")).dx - page.left,
      );
    }

    final (label, close) = await insets(inDialog: true);
    final (phoneLabel, phoneClose) = await insets(inDialog: false);
    expect(label, greaterThan(phoneLabel));
    expect(close, greaterThan(phoneClose));
  });

  group("extra credits", () {
    /// An active plan, paid by Alby Hub, with a Visa, and invoices taken.
    CreditsView credits({PaymentView? payment, CardPayWith? topUpWith}) =>
        subscribed(
          activePlan(until),
          wallets: [walletView(1)],
          invoice: true,
          payment: payment,
          topUpWith: topUpWith,
        );

    TextField amount(WidgetTester tester) =>
        tester.widget<TextField>(find.byType(TextField));

    testWidgets("buys an amount by the way picked", (tester) async {
      final t = await openPage(tester, credits());
      expect(within(ExtraCredits, "12,345 credits"), findsOneWidget);
      expect(find.text(extraAbout(credits())!), findsOneWidget);
      await tap(tester, "Buy credits");
      expect(amount(tester).controller!.text, "25");
      expect(find.text(r"From $10 to $1,000"), findsOneWidget);
      expect(find.text(topUpCreditWords(cents: 2500)), findsOneWidget);
      // The plan's method first, then the card, then a wallet or an invoice.
      expect(rows(tester), ["wallet:1", "card", "connect", "invoice"]);
      expect(picked(tester), "wallet:1");

      await tester.enterText(find.byType(TextField), "30");
      await tester.pump();
      final label = "Pay ${dollarWords(cents: 3000)} with Alby Hub";
      await tap(tester, label);
      expect(t.dispatched, const [
        BuyCreditsIntent(cents: 3000, by: WalletPayWith(id: 1)),
      ]);
      expect(launcher.opened, isEmpty);
    });

    testWidgets("names each way's button, and asks for Stripe's page for "
        "the card", (tester) async {
      final t = await openPage(tester, credits());
      await tap(tester, "Buy credits");
      await pick(tester, "Pay an invoice");
      expect(find.text("Show the invoice"), findsOneWidget);
      await pick(tester, "Visa ending in 4242");
      await tap(tester, "Continue to Stripe");
      expect(t.dispatched, const [
        BuyCreditsIntent(cents: 2500, by: CardPayWith()),
      ]);
    });

    testWidgets("buys nothing out of the offer's range", (tester) async {
      final t = await openPage(tester, credits());
      await tap(tester, "Buy credits");
      await tester.enterText(find.byType(TextField), "5");
      await tester.pump();
      expect(enabled(tester, "Pay with Alby Hub"), isFalse);
      expect(find.text(topUpCreditWords(cents: 500)), findsNothing);
      await tester.tap(find.text("Pay with Alby Hub"));
      expect(t.dispatched, isEmpty);
    });

    testWidgets("starts from the method picked for them last", (tester) async {
      await openPage(tester, credits(topUpWith: const CardPayWith()));
      await tap(tester, "Buy credits");
      expect(picked(tester), "card");
    });

    testWidgets("shows a payment for them in place, its amount held", (
      tester,
    ) async {
      final payment = paying(
        const ExpiredPaymentState(),
        purpose: PaymentPurpose.topUp,
        method: PayMethod.invoice,
        price: r"$40",
        wallet: null,
      );
      final t = await openPage(tester, credits(payment: payment));
      // Open for it, with its amount, as after a restart.
      expect(amount(tester).controller!.text, "40");
      expect(amount(tester).readOnly, isTrue);
      expect(find.text(expiredLine(payment)), findsOneWidget);
      expect(picked(tester), "invoice");
      await tap(tester, "Close");
      expect(t.dispatched, const [DismissPaymentIntent()]);
    });

    testWidgets("closes, forgetting the amount", (tester) async {
      final t = await openPage(tester, credits());
      await tap(tester, "Buy credits");
      await tester.enterText(find.byType(TextField), "70");
      await tap(tester, "Cancel");
      expect(find.byType(TextField), findsNothing);
      await tap(tester, "Buy credits");
      expect(amount(tester).controller!.text, "25");
      expect(t.dispatched, isEmpty);
    });

    testWidgets("comes back into view on a phone as it closes, focused", (
      tester,
    ) async {
      final t = await openPage(tester, credits(), size: const Size(390, 500));
      await tester.scrollUntilVisible(find.text("Buy credits"), 100);
      await press(tester, "Buy credits");
      await tester.pump();
      expect(find.byType(TextField), findsOneWidget);
      // Below the fold, unbuilt until scrolled to.
      final pay = find.text("Pay ${dollarWords(cents: 2500)} with Alby Hub");
      // The page's list, not the amount's field.
      final page = find.byType(Scrollable).first;
      await tester.scrollUntilVisible(pay, 100, scrollable: page);
      // Built in the list's child, but maybe not yet in view.
      await tester.ensureVisible(pay);
      await tester.pump();
      await tester.tap(pay);
      await show(
        tester,
        t,
        credits(
          payment: paying(
            const PaidPaymentState(),
            purpose: PaymentPurpose.topUp,
          ),
        ),
      );
      await tester.pumpAndSettle();
      final open = find.text("Buy credits");
      expect(focused(tester, open), isTrue);
      expect(open.hitTestable(), findsOneWidget);
    });

    testWidgets(
      "Enter in the amount pays on a computer",
      (tester) async {
        final t = await openPage(tester, credits());
        await tap(tester, "Buy credits");
        await tester.testTextInput.receiveAction(TextInputAction.done);
        await tester.pump();
        expect(t.dispatched, const [
          BuyCreditsIntent(cents: 2500, by: WalletPayWith(id: 1)),
        ]);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.linux),
    );

    testWidgets("Cloud spends trial and lapsed balances on Free", (
      tester,
    ) async {
      const runs = "Your cloud computer runs on them.";
      FreeView free(String? balance) =>
          FreeView(balance: balance, routines: "", routineWait: "");

      final t = await openPage(tester, credits());
      await tap(tester, "Buy credits");
      expect(chooser, findsOneWidget);

      final lapsed = duePlan(day(-3), paused: true);
      for (final plan in [lapsed, null]) {
        await show(tester, t, creditsView(null, plan: plan, free: free(runs)));
        expect(within(ExtraCredits, "12,345 credits"), findsOneWidget);
        expect(within(ExtraCredits, runs), findsOneWidget);
        expect(find.text("Buy credits"), findsNothing);
        expect(chooser, findsNothing);
      }

      for (final micro in [600, 0]) {
        final spent = creditsView(null, balanceMicro: micro, free: free(null));
        await show(tester, t, spent);
        expect(find.text("Extra credits"), findsNothing);
      }
    });

    testWidgets("only says those left while the plan can't spend them", (
      tester,
    ) async {
      await openPage(
        tester,
        subscribed(duePlan(day(-3), paused: true), wallets: [walletView(1)]),
      );
      expect(
        find.text(
          "Extra credits are kept, and work again once the plan is "
          "paid.",
        ),
        findsOneWidget,
      );
      expect(find.text("Buy credits"), findsNothing);
    });

    testWidgets("shows nothing with none left and none to buy", (tester) async {
      await openPage(tester, creditsView(null, balanceMicro: 0));
      expect(find.text("Extra credits"), findsNothing);
    });
  });

  group("the payment methods", () {
    testWidgets("lists each method, what it pays for, and its card on "
        "Stripe", (tester) async {
      final credits = subscribed(
        activePlan(until),
        topUpWith: const CardPayWith(),
      );
      final t = await openPage(tester, credits);
      for (final method in methodsOf(credits)) {
        expect(within(MethodsPanel, method.name), findsOneWidget);
      }
      expect(within(MethodsPanel, "Plan"), findsOneWidget);
      expect(within(MethodsPanel, "Credit purchases"), findsOneWidget);
      expect(within(MethodsPanel, "Card, through Stripe"), findsOneWidget);
      // Each half of a wallet's summary whole, where the line breaks.
      expect(
        within(
          MethodsPanel,
          walletSummary(
            walletView(1),
          ).split(" · ").map((part) => part.replaceAll(" ", " ")).join(" · "),
        ),
        findsNWidgets(2),
      );
      // Another wallet may still connect.
      expect(find.text("Add a payment method"), findsOneWidget);

      // The portal opens in the browser once it comes, and shows under the
      // card.
      await tap(tester, "Manage on Stripe");
      expect(t.dispatched, const [OpenPortalIntent()]);
      const url = "https://portal.invalid/";
      await show(
        tester,
        t,
        creditsView(
          null,
          plan: activePlan(until),
          card: visa,
          wallets: credits.methods.wallets,
          planWith: const WalletPayWith(id: 1),
          topUpWith: const CardPayWith(),
          connectWallet: true,
          addCard: false,
          portal: const ReadyPortalView(url: url),
        ),
      );
      expect(launcher.opened, [url]);
      // Its link in place of the card's button, under the card.
      final link = find.widgetWithText(FilledButton, "Manage on Stripe");
      expect(link, findsOneWidget);
      expect(find.text("Manage on Stripe"), findsOneWidget);
      expect(
        tester.getTopLeft(link).dy,
        greaterThan(
          tester.getBottomLeft(within(MethodsPanel, "Card, through Stripe")).dy,
        ),
      );
      expect(find.text("Waiting for Stripe…"), findsNothing);
      expect(find.text("Check for updates"), findsNothing);
      await tap(tester, "Close");
      expect(t.dispatched.last, const DismissPaymentIntent());
    });

    testWidgets("says when there are none, and what they wait for", (
      tester,
    ) async {
      await openPage(tester, creditsView(null, plan: activePlan(until)));
      expect(within(MethodsPanel, "None yet."), findsOneWidget);
      await openPage(tester, noPlan());
      expect(
        find.text(
          "None yet. You can add a payment method now, or when you "
          "start the plan.",
        ),
        findsOneWidget,
      );
    });

    testWidgets("disconnects a wallet once confirmed, saying if the plan "
        "then ends", (tester) async {
      final credits = subscribed(activePlan(until), card: null);
      final t = await openPage(tester, credits);
      final (:title, :body) = disconnectConfirm(
        credits,
        methodsOf(credits).first,
      );
      expect(
        body,
        "The plan renews with Alby Hub, so disconnecting ends the plan on "
        "${dayOf(until)} unless you choose another payment method. Revoke the "
        "connection in your wallet too.",
      );
      await tester.tap(find.text("Disconnect").first);
      await tester.pumpAndSettle();
      expect(find.text(title), findsOneWidget);
      expect(find.text(body), findsOneWidget);
      await tester.tap(find.text("Cancel"));
      await tester.pumpAndSettle();
      expect(t.dispatched, isEmpty);

      await tester.tap(find.text("Disconnect").first);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, "Disconnect"));
      await tester.pumpAndSettle();
      expect(t.dispatched, const [RemoveWalletIntent(id: 1)]);

      // Its button waits while the core removes it.
      await show(
        tester,
        t,
        subscribed(
          activePlan(until),
          card: null,
          changing: const RemoveWalletCreditsChange(id: 1),
        ),
      );
      final disconnects = find.ancestor(
        of: find.text("Disconnect"),
        matching: find.bySubtype<ButtonStyleButton>(),
      );
      expect(
        [
          for (final button in tester.widgetList<ButtonStyleButton>(
            disconnects,
          ))
            button.enabled,
        ],
        [false, true],
      );
    });

    testWidgets("adds a card on Stripe's page", (tester) async {
      final t = await openPage(
        tester,
        subscribed(activePlan(until), card: null),
      );
      await tap(tester, "Add a payment method");
      expect(rows(tester), ["new_card", "connect"]);
      expect(picked(tester), "new_card");
      await tap(tester, "Continue to Stripe");
      expect(t.dispatched, const [AddCardIntent()]);
    });

    testWidgets("closes the way to add one", (tester) async {
      final t = await openPage(
        tester,
        subscribed(activePlan(until), card: null),
      );
      await tap(tester, "Add a payment method");
      await tap(tester, "Cancel");
      expect(chooser, findsNothing);
      expect(find.text("Add a payment method"), findsOneWidget);
      expect(t.dispatched, isEmpty);
    });

    testWidgets("offers no way to add one where none may be added", (
      tester,
    ) async {
      await openPage(
        tester,
        creditsView(
          null,
          plan: activePlan(until),
          card: visa,
          planWith: const CardPayWith(),
          addCard: false,
        ),
      );
      expect(find.text("Add a payment method"), findsNothing);
    });

    testWidgets("shows a Lexe wallet read alone, without connecting again", (
      tester,
    ) async {
      final readOnly = walletView(
        1,
        kind: WalletKind.lexe,
        name: "Lexe",
        standing: const ReadOnlyWalletStanding(),
        pays: false,
      );
      await openPage(
        tester,
        subscribed(activePlan(until), card: null, wallets: [readOnly]),
      );
      for (final line in walletLines(readOnly)) {
        expect(within(MethodsPanel, line), findsOneWidget);
      }
      expect(find.text("Connect again"), findsNothing);
    });

    testWidgets("offers no new connection for a charge that failed", (
      tester,
    ) async {
      final retrying = walletView(
        1,
        standing: RetryingWalletStanding(why: "No budget", at: day(1)),
      );
      await openPage(
        tester,
        subscribed(activePlan(until), card: null, wallets: [retrying]),
      );
      expect(within(MethodsPanel, "Reason: No budget"), findsOneWidget);
      expect(find.text("Connect again"), findsNothing);
    });

    testWidgets("connects a revoked wallet again under its row", (
      tester,
    ) async {
      final revoked = walletView(
        1,
        kind: WalletKind.lexe,
        name: "Lexe",
        standing: const RevokedWalletStanding(why: "Revoked"),
        pays: false,
      );
      final credits = subscribed(
        activePlan(until),
        card: null,
        wallets: [revoked],
      );
      final t = await openPage(tester, credits);
      expect(
        find.text(
          "This connection was revoked, so lexe.bot can't charge the wallet. "
          "To pay with the wallet, connect the wallet again.",
        ),
        findsOneWidget,
      );
      await tap(tester, "Connect again");
      expect(t.dispatched, const [
        ConnectWalletIntent(how: LexeConnectHow(), replaces: 1),
      ]);
      await show(
        tester,
        t,
        subscribed(
          activePlan(until),
          card: null,
          wallets: [revoked],
          connect: const ConnectView(
            by: LexeConnectBy(),
            state: StartingConnectState(),
            replaces: 1,
          ),
        ),
      );
      // Under its row, not by "Add".
      expect(within(MethodsPanel, "Starting…"), findsOneWidget);
      expect(find.text("Connect again"), findsNothing);
      expect(chooser, findsNothing);
    });

    testWidgets("connects a wallet whose app approves again by its flow", (
      tester,
    ) async {
      final expired = walletView(
        1,
        name: "Alby Go",
        standing: const ExpiredWalletStanding(),
        pays: false,
      );
      final t = await openPage(
        tester,
        subscribed(activePlan(until), card: null, wallets: [expired]),
      );
      await tap(tester, "Connect again");
      expect(t.dispatched, const [
        ConnectWalletIntent(
          how: NwcConnectHow(wallet: NwcWallet.albyGo),
          replaces: 1,
        ),
      ]);
    });

    testWidgets("asks a pasted wallet's string again under its row", (
      tester,
    ) async {
      final pasted = walletView(
        1,
        name: "Zeus",
        standing: const ExpiredWalletStanding(),
        pays: false,
      );
      final t = await openPage(
        tester,
        subscribed(activePlan(until), card: null, wallets: [pasted]),
      );
      await press(tester, "Connect again");
      expect(t.dispatched, isEmpty);
      // The wallets to pick from, as no string is kept, where focus goes.
      expect(focused(tester, within(MethodsPanel, "Lexe")), isTrue);
      expect(within(MethodsPanel, "Other wallet"), findsOneWidget);
      await press(tester, "Cancel");
      expect(within(MethodsPanel, "Other wallet"), findsNothing);
      expect(focused(tester, find.text("Connect again")), isTrue);
    });
  });

  group("a payment's panel", () {
    testWidgets("charges a wallet, and says the person can leave while it "
        "waits for its answer", (tester) async {
      final t = await openPage(
        tester,
        noPlan(payment: paying(const ChargingPaymentState())),
      );
      expect(find.text("Charging your wallet…"), findsOneWidget);
      expect(
        find.text(
          "Your wallet may take a few minutes to respond. You can leave, and "
          "the charge goes on while you're away.",
        ),
        findsOne,
      );
      expect(find.textContaining("sats"), findsNothing);
      expect(find.text("Cancel"), findsNothing);

      // Its cost in sats, once the server says it.
      await show(
        tester,
        t,
        noPlan(payment: paying(const ChargingPaymentState(), sats: 41234)),
      );
      expect(find.text("41,234 sats"), findsOneWidget);
    });

    testWidgets("checks a charge with no answer again, or closes it, and "
        "says when it stays", (tester) async {
      const unsure =
          "lexe.bot's server didn't respond, so this charge may or may not "
          "have gone through. Checking again never charges twice.";
      const stays =
          "This message stays until lexe.bot can check your credit "
          "again.";
      final t = await openPage(
        tester,
        noPlan(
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
        noPlan(payment: paying(const UnconfirmedPaymentState(cantCheck: true))),
      );
      expect(find.text(unsure), findsOneWidget);
      expect(find.text(stays), findsOneWidget);
    });

    testWidgets("shows an invoice to pay, counting down", (tester) async {
      final copied = copies(tester);
      const bolt11 = "lnbc412340n1ptestonly";
      final expiresAt =
          DateTime.now()
              .add(const Duration(minutes: 10))
              .millisecondsSinceEpoch ~/
          1000;
      final invoice = paying(
        InvoicePaymentState(invoice: bolt11, sats: 41234, expiresAt: expiresAt),
        purpose: PaymentPurpose.topUp,
        method: PayMethod.invoice,
        sats: 41234,
        wallet: null,
      );
      final t = await openPage(
        tester,
        subscribed(activePlan(until), invoice: true, payment: invoice),
      );
      expect(find.byType(QrCode), findsOneWidget);
      expect(find.text(invoiceAmount(invoice, 41234)), findsOneWidget);
      expect(
        find.text("Pay this invoice from any Lightning wallet."),
        findsOneWidget,
      );
      // Centered, as a code to scan, with its words and buttons.
      final middle = tester.getCenter(find.byType(QrCode)).dx;
      for (final finder in [
        find.text(invoiceAmount(invoice, 41234)),
        find.text("Pay this invoice from any Lightning wallet."),
        find.textContaining("Expires in "),
        find.ancestor(
          of: find.text("Copy invoice"),
          matching: find.byType(Wrap),
        ),
      ]) {
        final center = tester.getCenter(finder.first).dx;
        expect(center, moreOrLessEquals(middle), reason: "$finder");
      }
      // On the page's middle, too.
      expect(middle, moreOrLessEquals(400));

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
      expect(copied, [bolt11]);
      await tap(tester, "Continue in your wallet");
      expect(launcher.opened, ["lightning:$bolt11"]);
      await tap(tester, "Close");
      expect(t.dispatched, const [DismissPaymentIntent()]);
    });

    testWidgets("says how each payment expired", (tester) async {
      final t = await openPage(tester, subscribed(activePlan(until)));
      for (final method in [
        PayMethod.invoice,
        PayMethod.wallet,
        PayMethod.card,
      ]) {
        final expired = paying(
          const ExpiredPaymentState(),
          purpose: PaymentPurpose.topUp,
          method: method,
        );
        await show(tester, t, subscribed(activePlan(until), payment: expired));
        expect(
          find.text(expiredLine(expired)),
          findsOneWidget,
          reason: "$method",
        );
      }
    });

    testWidgets("asks for a new invoice once one expired, as it was asked", (
      tester,
    ) async {
      final t = await openPage(
        tester,
        subscribed(activePlan(until), wallets: [walletView(1)], invoice: true),
      );
      await tap(tester, "Buy credits");
      await pick(tester, "Pay an invoice");
      await tap(tester, "Show the invoice");
      const byInvoice = BuyCreditsIntent(cents: 2500, by: InvoicePayWith());
      expect(t.dispatched, const [byInvoice]);

      final expired = paying(
        const ExpiredPaymentState(),
        purpose: PaymentPurpose.topUp,
        method: PayMethod.invoice,
        wallet: null,
      );
      await show(
        tester,
        t,
        subscribed(
          activePlan(until),
          wallets: [walletView(1)],
          invoice: true,
          payment: expired,
        ),
      );
      expect(find.text("This invoice expired unpaid."), findsOneWidget);
      t.dispatched.clear();
      await tap(tester, "New invoice");
      expect(t.dispatched, const [byInvoice]);
    });

    testWidgets("waits for Stripe's page beside what may be done about it, "
        "for each payment by card", (tester) async {
      const ready = ReadyPaymentState(url: "https://pay", expiresAt: 0);
      final t = await openPage(tester, subscribed(activePlan(until)));
      final cases = {
        "the plan": (
          noPlan(payment: paying(ready, method: PayMethod.card, wallet: null)),
          "Continue on Stripe",
        ),
        "a card": (
          subscribed(
            activePlan(until),
            card: null,
            payment: paying(
              ready,
              purpose: PaymentPurpose.card,
              method: PayMethod.card,
              price: null,
              wallet: null,
            ),
          ),
          "Add the card on Stripe",
        ),
        "a top-up": (
          subscribed(
            activePlan(until),
            payment: paying(
              ready,
              purpose: PaymentPurpose.topUp,
              method: PayMethod.card,
              wallet: null,
            ),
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

        await tester.tap(find.widgetWithText(FilledButton, link));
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
        noPlan(payment: paying(ready, method: PayMethod.card, wallet: null)),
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

    testWidgets("says the card's page is opening, then where it is", (
      tester,
    ) async {
      PaymentView card(PaymentState state) =>
          paying(state, method: PayMethod.card, wallet: null);
      final t = await openPage(
        tester,
        noPlan(payment: card(const StartingPaymentState())),
      );
      expect(find.text("Opening Stripe…"), findsOneWidget);
      expect(find.text("Continue on Stripe"), findsNothing);

      // Then the link to it, once it comes.
      await show(
        tester,
        t,
        noPlan(
          payment: card(
            const ReadyPaymentState(url: "https://pay", expiresAt: 0),
          ),
        ),
      );
      expect(find.text("Opening Stripe…"), findsNothing);
      final link = find.widgetWithText(FilledButton, "Continue on Stripe");
      expect(link, findsOneWidget);
      expect(find.text("Waiting for Stripe…"), findsOneWidget);
    });
  });

  group("where a payment or a flow shows, and what follows it", () {
    /// The places of a store over `credits`, and what it sends.
    (TestStore, Places) start(CreditsView credits) {
      final t = TestStore()
        ..signIn()
        ..apply(CreditsUpdate(credits: credits));
      return (t, placesOf(t.store));
    }

    final credits = subscribed(activePlan(until));
    CreditsView with_(PaymentView payment) =>
        subscribed(activePlan(until), payment: payment);
    CreditsView flow(ConnectState state, {int? replaces}) => subscribed(
      activePlan(until),
      connect: ConnectView(
        by: const LexeConnectBy(),
        state: state,
        replaces: replaces,
        wallet: 3,
      ),
    );

    test("shows a payment where it started, else by what it is for", () {
      final (t, places) = start(credits);
      for (final (purpose, place) in [
        (PaymentPurpose.plan, Place.plan),
        (PaymentPurpose.topUp, Place.extra),
        (PaymentPurpose.card, Place.add),
      ]) {
        final shown = with_(
          paying(const ChargingPaymentState(), purpose: purpose),
        );
        expect(places.paymentPlace(shown), place);
      }
      expect(places.paymentPlace(credits), isNull);

      places.startPayment(Place.retry, const RetryPlanIntent());
      expect(t.dispatched, const [RetryPlanIntent()]);
      final retrying = with_(paying(const ChargingPaymentState()));
      expect(places.paymentIn(Place.retry, retrying), retrying.payment);
      expect(places.paymentIn(Place.plan, retrying), isNull);
      expect(places.isOpen(Place.retry, retrying), isTrue);
      expect(places.isOpen(Place.plan, retrying), isFalse);
    });

    test("starts no payment over one the core or a wallet works on", () {
      for (final state in const [
        StartingPaymentState(),
        ChargingPaymentState(),
        UnconfirmedPaymentState(cantCheck: false),
      ]) {
        final (t, places) = start(with_(paying(state)));
        places.startPayment(
          Place.plan,
          const PayPlanIntent(by: WalletPayWith(id: 2)),
        );
        expect(t.dispatched, isEmpty, reason: "$state");
      }
    });

    test("drops one that waits on the user, for the new one", () {
      final invoice = paying(
        const InvoicePaymentState(invoice: "lnbc1", sats: 1, expiresAt: 0),
        purpose: PaymentPurpose.topUp,
        method: PayMethod.invoice,
      );
      final (t, places) = start(with_(invoice));
      const intent = BuyCreditsIntent(cents: 2500, by: CardPayWith());
      places.startPayment(Place.extra, intent);
      expect(t.dispatched, const [DismissPaymentIntent(), intent]);
    });

    test("says a payment paid, once, and closes its chooser", () async {
      final (t, places) = start(credits);
      final said = <String>[];
      final listening = places.said.listen(said.add);
      places
        ..openChooser(Place.extra)
        ..setDollars("30")
        ..startPayment(
          Place.extra,
          const BuyCreditsIntent(cents: 3000, by: WalletPayWith(id: 1)),
        );
      final paid = with_(
        paying(const PaidPaymentState(), purpose: PaymentPurpose.topUp),
      );
      // The core shows it until it reads the dismissal.
      t
        ..apply(CreditsUpdate(credits: paid))
        ..apply(CreditsUpdate(credits: paid));
      await Future<void>.delayed(Duration.zero);
      await listening.cancel();
      expect(said, [paidWords(paid.payment!)]);
      expect(t.dispatched.skip(1), const [DismissPaymentIntent()]);
      expect(places.isOpen(Place.extra, paid), isFalse);
      expect(places.dollars, isNull);
    });

    test('puts a failed "Retry now" in the plan\'s card, and else keeps '
        "it", () {
      final (t, places) = start(credits);
      places.startPayment(Place.retry, const RetryPlanIntent());
      final refused = with_(paying(failed));
      t.apply(CreditsUpdate(credits: refused));
      expect(places.tried, isTrue);
      expect(t.dispatched.last, const DismissPaymentIntent());
      expect(places.paymentIn(Place.retry, refused), isNull);

      // Started from the plan's chooser, it says why there, until closed.
      t
        ..apply(CreditsUpdate(credits: credits))
        ..dispatched.clear();
      const by = WalletPayWith(id: 1);
      places.startPayment(Place.plan, const PayPlanIntent(by: by));
      t.apply(CreditsUpdate(credits: refused));
      expect(t.dispatched, const [PayPlanIntent(by: by)]);
      expect(places.paymentIn(Place.plan, refused), refused.payment);
      // "Retry now" again forgets the last try.
      t.apply(CreditsUpdate(credits: credits));
      places.startPayment(Place.retry, const RetryPlanIntent());
      expect(places.tried, isFalse);
    });

    test("picks a wallet connected from a chooser", () {
      final (t, places) = start(credits);
      places.connectWallet(Place.plan, const LexeConnectHow());
      expect(t.dispatched, const [ConnectWalletIntent(how: LexeConnectHow())]);
      final starting = flow(const StartingConnectState());
      expect(places.flowPlace(starting), Place.plan);
      expect(places.isOpen(Place.plan, starting), isTrue);

      final connected = flow(const ConnectedConnectState());
      t
        ..apply(CreditsUpdate(credits: connected))
        ..apply(CreditsUpdate(credits: connected));
      expect(places.picks[Place.plan], "wallet:3");
      expect(t.dispatched.skip(1), const [DismissConnectIntent()]);
      expect(places.flowPlace(connected), isNull);
    });

    test("closes the way to add one once its wallet connects", () {
      final (t, places) = start(credits);
      places
        ..openChooser(Place.add)
        ..connectWallet(Place.add, const LexeConnectHow());
      t.apply(CreditsUpdate(credits: flow(const ConnectedConnectState())));
      expect(places.open, isEmpty);
      expect(places.picks, isEmpty);
    });

    test("stops asking for a wallet's string once it connects", () {
      final (t, places) = start(credits);
      places.paste(2);
      t.apply(
        CreditsUpdate(credits: flow(const StartingConnectState(), replaces: 2)),
      );
      expect(places.pasting, 2);
      t.apply(
        CreditsUpdate(
          credits: flow(const ConnectedConnectState(), replaces: 2),
        ),
      );
      expect(places.pasting, isNull);
    });

    test('shows a flow by the wallet it connects again, else by "Add"', () {
      final (_, places) = start(credits);
      expect(
        places.flowPlace(flow(const StartingConnectState(), replaces: 2)),
        Place.wallet(2),
      );
      expect(places.flowPlace(flow(const StartingConnectState())), Place.add);
    });

    test("closes a chooser with what shows in it", () {
      final ready = with_(
        paying(
          const ReadyPaymentState(url: "", expiresAt: 0),
          purpose: PaymentPurpose.topUp,
        ),
      );
      final (t, places) = start(ready);
      places
        ..openChooser(Place.extra)
        ..setDollars("30")
        ..close(Place.extra);
      expect(places.open, isEmpty);
      expect(places.dollars, isNull);
      expect(t.dispatched, const [DismissPaymentIntent()]);

      places.connectWallet(Place.plan, const LexeConnectHow());
      t
        ..apply(CreditsUpdate(credits: flow(const StartingConnectState())))
        ..dispatched.clear();
      places.close(Place.plan);
      expect(t.dispatched, const [DismissConnectIntent()]);
    });

    test("forgets every place as the account's session ends", () {
      final (t, places) = start(credits);
      places
        ..openChooser(Place.plan)
        ..pick(Place.plan, "card");
      t.apply(
        const SessionUpdate(
          session: SignedOutSessionView(signUpUnfinished: false),
        ),
      );
      expect(places.open, isEmpty);
      expect(places.picks, isEmpty);
    });

    testWidgets("keeps a payment in its place as the page closes, and opens "
        "its chooser on it as the page comes back", (tester) async {
      final t = await openPage(
        tester,
        subscribed(activePlan(until), wallets: [walletView(1)], invoice: true),
      );
      await tap(tester, "Buy credits");
      await tester.enterText(find.byType(TextField), "30");
      await pick(tester, "Pay an invoice");
      await tap(tester, "Show the invoice");
      final invoice = paying(
        InvoicePaymentState(invoice: "lnbc1", sats: 30000, expiresAt: day(1)),
        purpose: PaymentPurpose.topUp,
        method: PayMethod.invoice,
        price: dollarWords(cents: 3000),
        wallet: null,
      );
      t
        ..apply(
          CreditsUpdate(
            credits: subscribed(
              activePlan(until),
              wallets: [walletView(1)],
              invoice: true,
              payment: invoice,
            ),
          ),
        )
        ..dispatched.clear();

      // Leaving dismisses nothing.
      await tester.pumpWidget(const SizedBox());
      expect(t.dispatched, isEmpty);
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: CreditsPage(store: t.store),
        ),
      );
      expect(find.byType(QrCode), findsOneWidget);
      expect(
        tester.widget<TextField>(find.byType(TextField)).controller!.text,
        "30",
      );
      expect(picked(tester), "invoice");
    });
  });

  group("on a phone", () {
    testWidgets("its rows and buttons are each tall enough to tap", (
      tester,
    ) async {
      await openPage(tester, noPlan(), size: const Size(390, 3000));
      await tap(tester, "Start the plan");
      for (final row in [
        find.ancestor(
          of: find.text("Add a card"),
          matching: find.byType(InkWell),
        ),
        find.ancestor(
          of: find.text("Connect a wallet"),
          matching: find.byType(InkWell),
        ),
      ]) {
        expect(tester.getSize(row.first).height, greaterThanOrEqualTo(44));
      }
      expect(
        tester
            .getSize(find.widgetWithText(FilledButton, "Continue to Stripe"))
            .height,
        greaterThanOrEqualTo(44),
      );
      expect(tester.takeException(), isNull);
    });

    testWidgets("fits each panel at a phone's width with large text", (
      tester,
    ) async {
      tester.platformDispatcher.textScaleFactorTestValue = 1.5;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      for (final credits in [
        noPlan(),
        subscribed(activePlan(until), topUpWith: const CardPayWith()),
        subscribed(duePlan(day(-1), failure: failure)),
        subscribed(duePlan(day(-3), paused: true)),
      ]) {
        await openPage(tester, credits, size: const Size(320, 4000));
        expect(tester.takeException(), isNull);
      }
    });
  });
}
