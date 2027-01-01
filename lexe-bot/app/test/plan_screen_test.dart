// The plan where an account that can't run for want of one would write,
// and the core's words wherever an account is out of credit.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        Block,
        BrokenCreditsPlan,
        CardPayWith,
        ChatUpdate,
        ChatView,
        CheckPaymentIntent,
        ComebackView,
        ConnectState,
        ConnectView,
        ConnectWalletIntent,
        ConnectedConnectState,
        CreditsAction,
        CreditsUpdate,
        CreditsView,
        DismissConnectIntent,
        DismissPaymentIntent,
        EndedCreditsPlan,
        EndedPlanStanding,
        ErrorKind,
        ErrorView,
        FailedHomeState,
        FileCache,
        FocusIntent,
        HomeState,
        HomesUpdate,
        LexeConnectBy,
        LexeConnectHow,
        NextComputer,
        NoComputerHomeState,
        NoCreditTurnOutcome,
        NoPlanCreditsPlan,
        OfflineSyncState,
        OpenConnectState,
        OutCreditsStanding,
        PayMethod,
        PayPlanIntent,
        PaymentDueCreditsPlan,
        PaymentPurpose,
        PaymentState,
        PaymentView,
        PlanFailureView,
        ReadyPaymentState,
        ReadySessionView,
        RenewsCreditsPlan,
        RunView,
        SessionUpdate,
        StartingConnectState,
        StartingPaymentState,
        SyncView,
        TurnEndBlockContent,
        UnknownCreditsPlan,
        WalletKind,
        WalletPayWith,
        WalletView,
        WhyOut;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show LogicalKeyboardKey, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme, Space;
import 'package:lexe_bot/widget/blocks.dart' show CreditCallout;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/homes.dart' show HomeTile, computerDeleted;
import 'package:lexe_bot/widget/plan.dart' show PlanWelcome;
import 'package:lexe_bot/widget/wallet_connect.dart' show WalletConnect;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'credit_page_test.dart' show day;
import 'credit_views.dart'
    show activePlan, creditsView, duePlan, planView, visa, walletView;
import 'credits_simple_test.dart' show creditSummary;
import 'fake.dart';
import 'fixtures.dart'
    show RecordingLauncher, TestStore, cloudIn, replyBlock, userBlock;
import 'homes_test.dart' show homeLine, openHome, showHomeLine;
import 'pay_on_web_test.dart' show buttons;
import 'settings_fixture.dart' show overviewSettings;

const wide = Size(1280, 800);
const phone = Size(390, 844);

const welcome = "What should we do?";
const lead = "Ask about anything. Only you can read your chats and files.";

/// A Lexe wallet, connected and ready.
final lexeWallet = walletView(1, kind: WalletKind.lexe, name: "My Lexe wallet");

/// An account out of credit for `why`, which may connect a wallet if
/// `wallets`, and pay from `wallet` if connected, with `connect`'s flow and
/// `payment` under way if given.
CreditsView out(
  WhyOut why, {
  bool wallets = false,
  WalletView? wallet,
  ConnectView? connect,
  PaymentView? payment,
  bool withSummary = true,
}) {
  final active = why == WhyOut.usedUp || why == WhyOut.belowZero;
  return creditsView(
    why,
    balanceMicro: 0,
    summary: withSummary
        ? creditSummary(
            left: 0,
            standing: OutCreditsStanding(why: why),
            plan: switch (why) {
              WhyOut.noPlan => const NoPlanCreditsPlan(),
              WhyOut.broken => BrokenCreditsPlan(at: day(-40)),
              WhyOut.ended => EndedCreditsPlan(at: day(-40), filesAt: day(5)),
              WhyOut.lapsed => PaymentDueCreditsPlan(
                since: day(-40),
                graceUntil: day(-39),
                paused: true,
                filesAt: day(5),
                failedPrice: r"$25",
              ),
              _ when active => RenewsCreditsPlan(at: day(30)),
              _ => const UnknownCreditsPlan(),
            },
            action: switch (why) {
              WhyOut.noPlan ||
              WhyOut.broken ||
              WhyOut.ended => CreditsAction.seePlan,
              WhyOut.lapsed => CreditsAction.reviewPayment,
              _ => CreditsAction.none,
            },
            dailyCredits: null,
          )
        : null,
    plan: switch (why) {
      WhyOut.lapsed => duePlan(
        day(-40),
        paused: true,
        failure: PlanFailureView(at: day(-35), price: r"$25"),
      ),
      WhyOut.ended => planView(
        EndedPlanStanding(
          on_: day(-40),
          free: false,
          comeback: ComebackView(
            months: 1,
            price: r"$25",
            paidUntil: day(20),
            breaksAt: day(5),
          ),
        ),
      ),
      _ when active => activePlan(day(30)),
      _ => null,
    },
    card: active ? visa : null,
    planWith: active ? const CardPayWith() : null,
    addCard: !active,
    wallets: [?wallet],
    connectWallet: wallets,
    connect: connect,
    payment: payment,
  );
}

CreditsView limited(
  WhyOut why, {
  CreditsAction action = CreditsAction.seePlan,
}) => creditsView(
  why,
  summary: creditSummary(
    left: 0,
    standing: OutCreditsStanding(why: why),
    plan: const NoPlanCreditsPlan(),
    action: action,
  ),
);

/// The app on a phone, signed in with `credits`, or none read yet.
Future<TestStore> pumpApp(
  WidgetTester tester, {
  required CreditsView? credits,
  bool chats = true,
}) async {
  tester.view.physicalSize = phone * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()
    ..signIn()
    ..apply(overviewSettings());
  if (!chats) t.store.chats.value = const [];
  t.store.credits.value = credits;
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  return t;
}

/// The chat pane of a wide window, a new chat's until one opens, signed
/// in with `credits`, or none read yet.
Future<TestStore> pumpPane(WidgetTester tester, [CreditsView? credits]) async {
  final t = TestStore()..signIn();
  t.store.credits.value = credits;
  await pumpStore(tester, t.store);
  return t;
}

/// The plan offered above Chats when there's no active plan.
Future<TestStore> pumpPlan(WidgetTester tester, CreditsView credits) async {
  tester.view.physicalSize = wide * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  t.store.credits.value = credits;
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 440),
            child: ListView(children: [PlanWelcome(store: t.store)]),
          ),
        ),
      ),
    ),
  );
  return t;
}

/// The chat pane of a wide window over `store`.
Future<void> pumpStore(WidgetTester tester, ClientStore store) async {
  tester.view.physicalSize = wide * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(body: ChatPane(store: store)),
    ),
  );
}

/// The labels of the cloud home's tile's buttons.
List<String> tileButtons(WidgetTester tester) => find
    .descendant(
      of: find.widgetWithText(HomeTile, "Cloud"),
      matching: find.byType(OutlinedButton),
    )
    .evaluate()
    .map((button) => ((button.widget as OutlinedButton).child! as Text).data!)
    .toList();

/// A chooser's list of how to pay.
final chooser = find.byType(RadioGroup<String>);

/// The plan in the new chat's place.
final prompt = find.byType(PlanWelcome);

/// The key of the chooser's pick.
String? picked(WidgetTester tester) =>
    tester.widget<RadioGroup<String>>(chooser).groupValue;

/// Scrolls to the control that says `label`, and taps it.
Future<void> tap(WidgetTester tester, String label) async {
  await tester.ensureVisible(find.text(label));
  await tester.pump();
  await tester.tap(find.text(label));
  await tester.pump();
}

/// Draws what follows from `t`'s account's credit changing to `credits`.
Future<void> show(WidgetTester tester, TestStore t, CreditsView credits) async {
  t.apply(CreditsUpdate(credits: credits));
  await tester.pump();
}

/// The plan's payment of $25 on Stripe's page, in `state`.
PaymentView byCard(PaymentState state) => PaymentView(
  purpose: PaymentPurpose.plan,
  method: PayMethod.card,
  price: r"$25",
  months: 1,
  state: state,
);

/// Stripe's page, to pay on.
const page = ReadyPaymentState(url: "https://pay.invalid/", expiresAt: 0);

/// A Lexe wallet's flow, in `state`, which connected `wallet`.
ConnectView lexeFlow(ConnectState state, {int? wallet}) =>
    ConnectView(by: const LexeConnectBy(), state: state, wallet: wallet);

void main() {
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  group("out of credit", () {
    testWidgets("an asleep cloud home says why and "
        "leads to Credits", (tester) async {
      final t = await pumpApp(tester, credits: out(WhyOut.noPlan));
      final line = homeLine("Cloud");
      final cases = {
        WhyOut.noPlan: "No plan",
        WhyOut.broken: "No plan",
        WhyOut.lapsed: "Plan lapsed",
        WhyOut.ended: "Plan lapsed",
        WhyOut.usedUp: "Out of credits",
        WhyOut.belowZero: "Credit below zero",
        WhyOut.unknown: "Out of credit",
      };
      for (final MapEntry(key: why, value: words) in cases.entries) {
        t.apply(CreditsUpdate(credits: out(why)));
        await tester.pump();
        // The plan above the chats may push the homes out of view.
        await showHomeLine(tester, "Cloud");
        final status = find.descendant(of: line, matching: find.text(words));
        expect(status, findsOne, reason: "$why");
      }

      await openHome(tester, "Cloud");
      expect(tileButtons(tester), ["See your credit"]);
      expect(find.text("Asleep"), findsNothing);
    });

    testWidgets("coming back to the app reads the credit again, once it "
        "was read", (tester) async {
      final t = await pumpApp(tester, credits: out(WhyOut.noPlan));
      Future<bool> checksOnResume() async {
        t.dispatched.clear();
        tester.binding
          ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
          ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
        await tester.pump();
        return t.dispatched.contains(const CheckPaymentIntent());
      }

      expect(await checksOnResume(), isTrue);
      t.store.credits.value = null;
      expect(await checksOnResume(), isFalse);
    });
  });

  group("without a plan", () {
    testWidgets(
      "a blocked new chat links to the existing plan checkout",
      (tester) async {
        final t = await pumpPane(tester, limited(WhyOut.noPlan));
        expect(find.text("You need a plan to start a chat."), findsOneWidget);
        expect(find.byType(Composer), findsNothing);
        expect(t.dispatched.whereType<FocusIntent>(), isEmpty);

        await tap(tester, "See plan");
        await tester.pumpAndSettle();
        await tap(tester, "Start plan");
        await tap(tester, "Continue to Stripe");
        expect(t.dispatched.last, const PayPlanIntent(by: CardPayWith()));
      },
      variant: TargetPlatformVariant.only(TargetPlatform.macOS),
    );

    testWidgets("its cloud home says why, and leads to the credit", (
      tester,
    ) async {
      final t = await pumpApp(tester, credits: out(WhyOut.noPlan));
      await openHome(tester, "Cloud");
      final tile = find.widgetWithText(HomeTile, "Cloud");
      expect(
        find.descendant(of: tile, matching: find.text("No plan")),
        findsOne,
      );
      expect(tileButtons(tester), ["See your credit"]);
      expect(find.text("Asleep"), findsNothing);

      // A wake refused for want of it says the same.
      t.apply(
        HomesUpdate(
          homes: cloudIn(
            const FailedHomeState(
              error: ErrorView(kind: ErrorKind.noCredit, message: "Core's"),
            ),
          ),
        ),
      );
      await tester.pump();
      expect(
        find.descendant(of: tile, matching: find.text("No plan")),
        findsOne,
      );
      expect(tileButtons(tester), ["See your credit"]);

      // A lapsed plan says so.
      t.apply(CreditsUpdate(credits: out(WhyOut.lapsed)));
      await tester.pump();
      expect(
        find.descendant(of: tile, matching: find.text("Plan lapsed")),
        findsOne,
      );
    });

    testWidgets("picks how to pay in place, by keyboard, and closes back to "
        "its button", (tester) async {
      final t = await pumpPlan(tester, out(WhyOut.noPlan, wallets: true));
      FocusNode focusOf(String label) =>
          Focus.of(tester.element(find.text(label)));
      FocusNode radio(String key) => tester
          .widget<Radio<String>>(
            find.byWidgetPredicate(
              (widget) => widget is Radio<String> && widget.value == key,
            ),
          )
          .focusNode!;
      focusOf("Start the plan").requestFocus();
      await tester.pump();

      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      expect(find.text("Start the plan"), findsNothing);
      expect(find.text("Start your plan"), findsOneWidget);
      expect(find.byType(CreditsPage), findsNothing);
      expect(picked(tester), "new_card");
      expect(radio("new_card").hasPrimaryFocus, isTrue);
      expect(find.byType(WalletConnect), findsNothing);

      // Bitcoin, then the card again.
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      expect(picked(tester), "connect");
      expect(radio("connect").hasPrimaryFocus, isTrue);
      expect(find.byType(WalletConnect), findsOneWidget);
      expect(find.text("Lexe"), findsOneWidget);
      expect(find.text("Continue to Stripe"), findsNothing);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
      await tester.pump();
      expect(picked(tester), "new_card");
      expect(find.byType(WalletConnect), findsNothing);
      expect(find.text("Continue to Stripe"), findsOneWidget);

      focusOf("Cancel").requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      await tester.pump();
      expect(chooser, findsNothing);
      expect(focusOf("Start the plan").hasPrimaryFocus, isTrue);
      // No connection's flow was under way to end, nor a payment.
      expect(t.dispatched.whereType<DismissConnectIntent>(), isEmpty);
      expect(t.dispatched.whereType<DismissPaymentIntent>(), isEmpty);
    });

    testWidgets("ends a connection's flow left under way, and then takes the "
        "card", (tester) async {
      final t = await pumpPlan(tester, out(WhyOut.noPlan, wallets: true));
      await tap(tester, "Start the plan");
      await tap(tester, "Connect a wallet");
      await tap(tester, "Lexe");
      expect(
        t.dispatched.last,
        const ConnectWalletIntent(how: LexeConnectHow()),
      );
      final starting = lexeFlow(const StartingConnectState());
      await show(
        tester,
        t,
        out(WhyOut.noPlan, wallets: true, connect: starting),
      );
      expect(find.text("Starting…"), findsOneWidget);
      // The pick holds while it goes.
      await tap(tester, "Add a card");
      expect(picked(tester), "connect");

      final open = lexeFlow(
        OpenConnectState(link: "https://connect.invalid/", expiresAt: day(1)),
      );
      await show(tester, t, out(WhyOut.noPlan, wallets: true, connect: open));
      await tap(tester, "Cancel");
      expect(t.dispatched.last, const DismissConnectIntent());
      await show(tester, t, out(WhyOut.noPlan, wallets: true));
      expect(find.text("Lexe"), findsOneWidget);
      await tap(tester, "Add a card");
      expect(find.text("Continue to Stripe"), findsOneWidget);
    });

    testWidgets("pays from a wallet once it is connected", (tester) async {
      final t = await pumpPlan(tester, out(WhyOut.noPlan, wallets: true));
      await tap(tester, "Start the plan");
      await tap(tester, "Connect a wallet");
      await tap(tester, "Lexe");
      await show(
        tester,
        t,
        out(
          WhyOut.noPlan,
          wallets: true,
          wallet: lexeWallet,
          connect: lexeFlow(
            const ConnectedConnectState(),
            wallet: lexeWallet.id,
          ),
        ),
      );
      expect(picked(tester), "wallet:1");
      expect(buttons(tester, within: prompt), [
        r"Pay $25 with My Lexe wallet",
        "Cancel",
      ]);
      await tester.tap(
        find.widgetWithText(FilledButton, r"Pay $25 with My Lexe wallet"),
      );
      expect(t.dispatched.last, const PayPlanIntent(by: WalletPayWith(id: 1)));

      // By card again, with the wallet still to pick.
      await tap(tester, "Add a card");
      expect(buttons(tester, within: prompt), ["Continue to Stripe", "Cancel"]);
      expect(find.text("My Lexe wallet"), findsOneWidget);
    });

    testWidgets("opens Stripe's page once it comes, and takes no other pick "
        "until it is cancelled", (tester) async {
      final t = await pumpPlan(tester, out(WhyOut.noPlan, wallets: true));
      await tap(tester, "Start the plan");
      await tap(tester, "Continue to Stripe");
      for (final PaymentState state in [const StartingPaymentState(), page]) {
        expect(launcher.opened, isEmpty);
        await show(
          tester,
          t,
          out(WhyOut.noPlan, wallets: true, payment: byCard(state)),
        );
        await tap(tester, "Connect a wallet");
        expect(picked(tester), "new_card", reason: "$state");
      }
      expect(launcher.opened, [page.url]);
      expect(find.text("Waiting for Stripe…"), findsOneWidget);

      await tester.tap(find.widgetWithText(TextButton, "Cancel"));
      expect(t.dispatched.last, const DismissPaymentIntent());
      await show(tester, t, out(WhyOut.noPlan, wallets: true));
      await tap(tester, "Connect a wallet");
      expect(picked(tester), "connect");
      expect(launcher.opened, hasLength(1));
    });

    testWidgets("offers no Bitcoin where wallets are off", (tester) async {
      await pumpPlan(tester, out(WhyOut.noPlan));
      await tap(tester, "Start the plan");
      expect(find.text("Add a card"), findsOneWidget);
      expect(find.text("Connect a wallet"), findsNothing);
    });

    for (final (why, open) in [
      (WhyOut.lapsed, "Choose"),
      (WhyOut.ended, "Restart the plan"),
    ]) {
      testWidgets("a plan that lapsed asks to come back, by card or Bitcoin: "
          "${why.name}", (tester) async {
        final t = await pumpPlan(tester, out(why, wallets: true));
        expect(find.text("Your plan has lapsed"), findsOneWidget);
        expect(find.text("Start the plan"), findsNothing);
        expect(find.text("Cancel any time."), findsNothing);
        expect(find.byType(Composer), findsNothing);

        await tap(tester, open);
        await tap(tester, "Continue to Stripe");
        expect(t.dispatched.last, const PayPlanIntent(by: CardPayWith()));

        await tap(tester, "Connect a wallet");
        expect(find.byType(WalletConnect), findsOneWidget);
        await show(tester, t, out(why, wallets: true, wallet: lexeWallet));
        await tap(tester, "My Lexe wallet");
        await tap(tester, r"Pay $25 with My Lexe wallet");
        expect(
          t.dispatched.last,
          const PayPlanIntent(by: WalletPayWith(id: 1)),
        );
      });
    }

    testWidgets("says under its heading that its home's computer was "
        "deleted, and when", (tester) async {
      final t = await pumpPlan(tester, out(WhyOut.broken));
      t.apply(
        HomesUpdate(
          homes: cloudIn(
            const NoComputerHomeState(
              deletedAt: 1700000000,
              next: NextComputer.withPlan,
            ),
          ),
        ),
      );
      await tester.pump();
      expect(find.text("Start your plan"), findsOneWidget);
      final said = computerDeleted(t.store.selectedHome!)!;
      expect(
        find.descendant(of: prompt, matching: find.text(said)),
        findsOneWidget,
      );
    });

    testWidgets("a phone shows the plan in Chats and the limit in a new "
        "chat", (tester) async {
      await pumpApp(tester, credits: limited(WhyOut.noPlan), chats: false);
      expect(find.text("Start your plan"), findsOneWidget);
      expect(find.text("Your chats will show here."), findsNothing);

      await tester.tap(find.text("New chat"));
      await tester.pumpAndSettle();
      expect(find.text("You need a plan to start a chat."), findsOneWidget);
      expect(find.byType(Composer), findsNothing);
    });

    testWidgets(
      "a wake refusal still uses the core's words while awaiting a summary",
      (tester) async {
        final credits = out(WhyOut.lapsed, withSummary: false);
        final t = await pumpPane(tester, credits);
        t.apply(
          const ChatUpdate(
            chat: ChatView(
              id: "a",
              home: "cloud",
              title: "Look at my notes",
              run: RunView.idle,
              modelQuiet: false,
              pending: true,
              held: false,
              browser: false,
            ),
          ),
        );
        await tester.pump();
        expect(find.byType(Composer), findsOneWidget);
        expect(
          find.widgetWithText(CreditCallout, credits.whyOutMessage!),
          findsOneWidget,
        );
        expect(find.textContaining("Waiting for"), findsNothing);

        // A wake refused for want of credit gives the core's words.
        t.apply(
          HomesUpdate(
            homes: cloudIn(
              const FailedHomeState(
                error: ErrorView(kind: ErrorKind.noCredit, message: "Core's"),
              ),
            ),
          ),
        );
        await tester.pump();
        expect(find.widgetWithText(CreditCallout, "Core's"), findsOneWidget);
        await tester.tap(
          find.widgetWithText(OutlinedButton, "See your credit"),
        );
        await tester.pumpAndSettle();
        expect(find.byType(CreditsPage), findsOneWidget);
      },
    );

    testWidgets("becomes the welcome once the plan is paid, and says so", (
      tester,
    ) async {
      final announced = <String>[];
      tester.binding.defaultBinaryMessenger
          .setMockDecodedMessageHandler<Object?>(SystemChannels.accessibility, (
            message,
          ) async {
            final event = message! as Map<Object?, Object?>;
            if (event["type"] == "announce") {
              announced.add(
                (event["data"]! as Map<Object?, Object?>)["message"]! as String,
              );
            }
            return null;
          });
      addTearDown(
        () => tester.binding.defaultBinaryMessenger
            .setMockDecodedMessageHandler(SystemChannels.accessibility, null),
      );
      tester.platformDispatcher.accessibilityFeaturesTestValue =
          const FakeAccessibilityFeatures(supportsAnnounce: true);
      addTearDown(
        tester.platformDispatcher.clearAccessibilityFeaturesTestValue,
      );

      final t = await pumpPane(tester, limited(WhyOut.noPlan));
      final paid = TestStore()..signIn();
      t.apply(CreditsUpdate(credits: paid.store.credits.value));
      await tester.pump();
      expect(find.text(welcome), findsOneWidget);
      expect(find.text("Start your plan"), findsNothing);
      expect(find.byType(Composer), findsOneWidget);
      expect(find.text(lead), findsOneWidget);
      expect(announced, [welcome]);
    });

    testWidgets("on the fake, paying on Stripe's page turns the screen into "
        "the welcome", (tester) async {
      final store = (await tester.runAsync(() async {
        final store = startFake("checkout_paid");
        await until(() => store.credits.value != null);
        return store;
      }))!;
      await pumpStore(tester, store);
      await tap(tester, "See plan");
      await tester.pumpAndSettle();
      await tap(tester, "Start plan");
      await tap(tester, "Continue to Stripe");
      await tester.runAsync(() => until(() => launcher.opened.isNotEmpty));
      expect(launcher.opened.single, startsWith("https://checkout.invalid/"));
      await tester.runAsync(
        () => until(() {
          final at = store.credits.value?.summary?.standing;
          return at != null && at is! OutCreditsStanding;
        }),
      );
      await tester.tap(find.byTooltip("Close").last);
      await tester.pumpAndSettle();
      expect(find.text(welcome), findsOneWidget);
      expect(find.byType(Composer), findsOneWidget);
    });
  });

  group("used up", () {
    testWidgets("shows the limit where a new chat would compose", (
      tester,
    ) async {
      await pumpPane(
        tester,
        limited(WhyOut.usedUp, action: CreditsAction.none),
      );
      expect(
        find.text("Out of credits. This week's credits are used up."),
        findsOneWidget,
      );
      expect(find.text(welcome), findsNothing);
      expect(find.byType(Composer), findsNothing);
    });

    testWidgets("a turn ended for it gives the core's words", (tester) async {
      final t = await pumpPane(tester, out(WhyOut.usedUp));
      t.openChat([
        const Block(
          key: "end",
          at: 3,
          content: TurnEndBlockContent(
            outcome: NoCreditTurnOutcome(message: "Core's"),
          ),
        ),
      ]);
      await tester.pump();
      expect(find.widgetWithText(CreditCallout, "Core's"), findsOneWidget);
    });

    testWidgets("an asleep home's chat says why it waits", (tester) async {
      final t = TestStore()..signIn();
      final credits = out(WhyOut.usedUp, withSummary: false);
      t.apply(CreditsUpdate(credits: credits));
      t.apply(
        const ChatUpdate(
          chat: ChatView(
            id: "a",
            home: "cloud",
            title: "Look at my notes",
            run: RunView.queued,
            modelQuiet: false,
            pending: false,
            held: true,
            browser: false,
          ),
        ),
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: ChatPane(store: t.store)),
        ),
      );
      expect(
        find.widgetWithText(CreditCallout, credits.whyOutMessage!),
        findsOneWidget,
      );
      expect(find.text("Queued"), findsNothing);
    });

    testWidgets("a refused cloud home gives the core's words", (tester) async {
      final t = await pumpApp(tester, credits: out(WhyOut.usedUp));
      t.apply(
        HomesUpdate(
          homes: cloudIn(
            const FailedHomeState(
              error: ErrorView(kind: ErrorKind.noCredit, message: "Core's"),
            ),
          ),
        ),
      );
      await openHome(tester, "Cloud");
      final tile = find.widgetWithText(HomeTile, "Cloud");
      expect(
        find.descendant(of: tile, matching: find.text("Core's")),
        findsOne,
      );
      expect(tileButtons(tester), ["See your credit"]);
    });
  });

  group("before the credit is read", () {
    /// The quiet frame in a new chat's place.
    Finder unread() => find.bySemanticsLabel("Loading");

    /// An active plan's credit, as read.
    CreditsView active() => (TestStore()..signIn()).store.readCredit!;

    testWidgets("a new chat is its frame, quiet, then the welcome", (
      tester,
    ) async {
      final t = await pumpPane(tester);
      expect(find.text("New chat"), findsOneWidget);
      expect(unread(), findsOneWidget);
      expect(find.text(welcome), findsNothing);
      expect(find.byType(Composer), findsNothing);

      t.apply(CreditsUpdate(credits: active()));
      await tester.pump();
      expect(unread(), findsNothing);
      expect(find.text(lead), findsOneWidget);
      expect(find.byType(Composer), findsOneWidget);
    });

    testWidgets("a new chat is quiet, then the limit, and never composes", (
      tester,
    ) async {
      final t = await pumpPane(tester);
      expect(unread(), findsOneWidget);
      expect(find.text("You need a plan to start a chat."), findsNothing);
      expect(find.byType(Composer), findsNothing);

      t.apply(CreditsUpdate(credits: limited(WhyOut.noPlan)));
      await tester.pump();
      expect(find.text("You need a plan to start a chat."), findsOneWidget);
      expect(find.text(welcome), findsNothing);
      expect(find.byType(Composer), findsNothing);
    });

    testWidgets("says why the sync is offline, in the core's words", (
      tester,
    ) async {
      final t = await pumpPane(tester);
      t.apply(
        const SessionUpdate(
          session: ReadySessionView(
            account: AccountView(
              number: "1234 567 894",
              emailRefused: false,
              changingPassword: false,
              noRecoveryCode: false,
              fileCache: FileCache.mb100,
              modelConsent: true,
              sendsFeedback: true,
              erases: false,
              erasesEntries: false,
              sync_: SyncView(
                state: OfflineSyncState(
                  error: ErrorView(
                    kind: ErrorKind.network,
                    message: "lexe.bot can't be reached.",
                  ),
                ),
                withheld: 0,
                forged: 0,
                firstSync: false,
              ),
            ),
          ),
        ),
      );
      await tester.pump();
      expect(find.text("lexe.bot can't be reached."), findsOneWidget);
      expect(find.text(welcome), findsNothing);
      expect(find.byType(Composer), findsNothing);
    });

    testWidgets("an open chat shows its messages, and composes once read", (
      tester,
    ) async {
      final t = await pumpPane(tester);
      t.openChat([
        userBlock("u", "Look at my notes"),
        replyBlock("r", "They're in notes.md."),
      ]);
      await tester.pump();
      expect(find.text("Look at my notes", findRichText: true), findsWidgets);
      expect(
        find.text("They're in notes.md.", findRichText: true),
        findsOneWidget,
      );
      expect(find.byType(Composer), findsNothing);

      t.apply(CreditsUpdate(credits: active()));
      await tester.pump();
      expect(find.byType(Composer), findsOneWidget);
    });

    testWidgets("a cloud home that would wake leads to the credit instead "
        "while the account is out of it, for any reason", (tester) async {
      final t = await pumpApp(tester, credits: null);
      await openHome(tester, "Cloud");
      const failed = FailedHomeState(
        error: ErrorView(kind: ErrorKind.other, message: "No host"),
      );
      const deleted = NoComputerHomeState(
        deletedAt: 1700000000,
        next: NextComputer.whenUsed,
      );
      final cases = <(HomeState, String)>[
        (failed, "Try again"),
        (deleted, "Start now"),
      ];
      for (final (state, wake) in cases) {
        t.apply(HomesUpdate(homes: cloudIn(state)));
        final standings = <(CreditsView?, List<String>)>[
          (null, []),
          (out(WhyOut.usedUp), ["See your credit"]),
          (out(WhyOut.belowZero), ["See your credit"]),
          (out(WhyOut.noPlan), ["See your credit"]),
          (out(WhyOut.lapsed), ["See your credit"]),
          (out(WhyOut.ended), ["See your credit"]),
          (active(), [wake]),
        ];
        for (final (credits, buttons) in standings) {
          t.store.credits.value = credits;
          await tester.pump();
          final why = "$wake, ${credits?.summary?.standing}";
          expect(tileButtons(tester), buttons, reason: why);
        }
      }
    });

    testWidgets("a cloud home is asleep, offering no wake, until read", (
      tester,
    ) async {
      final t = await pumpApp(tester, credits: null);
      await openHome(tester, "Cloud");
      Finder status(String text) => find.descendant(
        of: find.widgetWithText(HomeTile, "Cloud"),
        matching: find.text(text),
      );
      expect(status("Asleep"), findsOne);
      expect(tileButtons(tester), isEmpty);

      t.apply(CreditsUpdate(credits: out(WhyOut.noPlan)));
      await tester.pump();
      expect(status("No plan"), findsOne);
      expect(tileButtons(tester), ["See your credit"]);

      t.apply(CreditsUpdate(credits: active()));
      await tester.pump();
      expect(status("Asleep"), findsOne);
      expect(tileButtons(tester), ["Wake now"]);
    });
  });

  group("the plan's look", () {
    for (final (size, sizeName) in [
      (const Size(320, 568), "phone"),
      (wide, "wide"),
    ]) {
      for (final scale in [1.0, 2.0]) {
        for (final mode in [ThemeMode.light, ThemeMode.dark]) {
          testWidgets(
            "fits the offer, its chooser, the wait and the wallets: $sizeName, "
            "text x$scale, ${mode.name}",
            (tester) async {
              tester.view.physicalSize = size * tester.view.devicePixelRatio;
              tester.platformDispatcher.textScaleFactorTestValue = scale;
              addTearDown(tester.view.resetPhysicalSize);
              addTearDown(
                tester.platformDispatcher.clearTextScaleFactorTestValue,
              );
              final semantics = tester.ensureSemantics();
              final t = TestStore()..signIn();
              t.store.credits.value = out(WhyOut.noPlan, wallets: true);
              await tester.pumpWidget(
                MaterialApp(
                  theme: mode == ThemeMode.dark
                      ? LxTheme.dark()
                      : LxTheme.light(),
                  home: Scaffold(
                    body: ListView(
                      padding: const EdgeInsets.all(Space.s400),
                      children: [PlanWelcome(store: t.store)],
                    ),
                  ),
                ),
              );
              await tester.pump();
              expect(find.text("Start your plan"), findsOneWidget);
              Future<void> labeled() => expectLater(
                tester,
                meetsGuideline(labeledTapTargetGuideline),
              );

              await labeled();
              await tap(tester, "Start the plan");
              expect(chooser, findsOneWidget);
              await labeled();

              await show(
                tester,
                t,
                out(WhyOut.noPlan, wallets: true, payment: byCard(page)),
              );
              expect(find.text("Waiting for Stripe…"), findsOneWidget);

              await show(tester, t, out(WhyOut.noPlan, wallets: true));
              await tap(tester, "Connect a wallet");
              expect(find.byType(WalletConnect), findsOneWidget);
              await labeled();
              expect(tester.takeException(), isNull);
              semantics.dispose();
            },
          );
        }
      }
    }
  });
}
