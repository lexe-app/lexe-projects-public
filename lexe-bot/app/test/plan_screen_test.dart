// The plan where an account that can't run for want of one would write,
// and the core's words wherever an account is out of credit.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        ActivePlanStanding,
        Block,
        CanView,
        ChatUpdate,
        ChatView,
        CheckPaymentIntent,
        ComebackView,
        ConnectView,
        CreditsUpdate,
        CreditsView,
        DismissConnectIntent,
        DismissPaymentIntent,
        ErrorKind,
        ErrorView,
        FailedHomeState,
        FileCache,
        FocusIntent,
        HomeState,
        HomesUpdate,
        LexeConnectBy,
        MethodsView,
        NextComputer,
        NoComputerHomeState,
        NoCreditTurnOutcome,
        OfferView,
        OfflineSyncState,
        PayMethod,
        PaymentPurpose,
        PaymentState,
        PaymentView,
        PlanAction,
        PlanCheckoutIntent,
        PlanState,
        PlanView,
        ReadyPaymentState,
        ReadySessionView,
        ReadyWalletStanding,
        RunView,
        SessionUpdate,
        StartingConnectState,
        StartingPaymentState,
        SyncView,
        TurnEndBlockContent,
        WalletKind,
        WalletView,
        WhyOut;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show LogicalKeyboardKey, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/credits.dart'
    show CreditsPage, PlanPrompt, WalletCard;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme, Space;
import 'package:lexe_bot/widget/blocks.dart' show CreditCallout;
import 'package:lexe_bot/widget/chats.dart' show CreditsLabel;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/homes.dart' show HomeTile;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fake.dart';
import 'fixtures.dart'
    show RecordingLauncher, TestStore, cloudIn, replyBlock, userBlock;
import 'homes_test.dart' show homeLine, openHome;
import 'pay_on_web_test.dart' show buttons;

const wide = Size(1280, 800);
const phone = Size(390, 844);

const welcome = "What should we do?";
const lead = "Ask about anything. Only you can read your chats and files.";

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

/// A Lexe wallet, connected and ready.
const lexeWallet = WalletView(
  kind: WalletKind.lexe,
  name: "My Lexe wallet",
  connectedAt: 1794700800,
  standing: ReadyWalletStanding(),
  id: 1,
  pays: true,
);

/// An account out of credit for `why`, which may connect a wallet if
/// `wallets`, and pay from `wallet` if connected, with `connect`'s flow and
/// `payment` under way if given.
CreditsView out(
  WhyOut why, {
  bool wallets = false,
  WalletView? wallet,
  ConnectView? connect,
  PaymentView? payment,
}) => CreditsView(
  balanceMicro: 0,
  balance: "0 credits",
  spendable: "0 credits",
  outOfCredit: true,
  whyOut: why,
  whyOutMessage: "The core's words for ${why.name}.",
  plan: switch (why) {
    WhyOut.lapsed => const PlanView(
      name: "lexe.bot",
      state: PlanState.lapsed,
      paidUntil: 1790000000,
      method: PayMethod.card,
      comeback: ComebackView(
        months: 2,
        price: r"$50",
        paidUntil: 1795000000,
        breaksAt: 1793000000,
      ),
      standing: ActivePlanStanding(
        until: 1790000000,
        renews: true,
        free: false,
      ),
    ),
    WhyOut.usedUp => const PlanView(
      name: "lexe.bot",
      state: PlanState.active,
      paidUntil: 1795000000,
      method: PayMethod.card,
      standing: ActivePlanStanding(
        until: 1795000000,
        renews: true,
        free: false,
      ),
    ),
    _ => null,
  },
  wallet: wallet,
  connect: connect,
  payment: payment,
  can: CanView(
    plan: switch (why) {
      WhyOut.lapsed => PlanAction.comeBack,
      WhyOut.usedUp => PlanAction.manage,
      _ => PlanAction.start,
    },
    planBy: switch (why) {
      WhyOut.usedUp => const [],
      _ when wallet != null => const [PayMethod.card, PayMethod.wallet],
      _ => const [PayMethod.card],
    },
    topUpBy: why == WhyOut.usedUp ? const [PayMethod.card] : const [],
    connectWallet: wallets,
    addCard: false,
    invoice: false,
  ),
  offer: offer,
  methods: MethodsView(wallets: []),
);

/// The app on a phone, signed in with `credits`, or none read yet.
Future<TestStore> pumpApp(
  WidgetTester tester, {
  required CreditsView? credits,
  bool chats = true,
}) async {
  tester.view.physicalSize = phone * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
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

void main() {
  group("out of credit", () {
    testWidgets("an asleep cloud home says why as the credit line does, and "
        "leads to the credit", (tester) async {
      final t = await pumpApp(tester, credits: out(WhyOut.noPlan));
      final line = homeLine("Cloud");
      final pill = find.descendant(
        of: find.byType(CreditsLabel).first,
        matching: find.byType(Text),
      );
      Color? colorOf(Finder text) => tester.widget<Text>(text).style?.color;

      final cases = {
        WhyOut.noPlan: "No plan",
        WhyOut.broken: "No plan",
        WhyOut.lapsed: "Plan lapsed",
        WhyOut.usedUp: "Allowance used up",
        WhyOut.belowZero: "Credit below zero",
        WhyOut.unknown: "Out of credit",
      };
      for (final MapEntry(key: why, value: words) in cases.entries) {
        t.apply(CreditsUpdate(credits: out(why)));
        await tester.pump();
        final status = find.descendant(of: line, matching: find.text(words));
        expect(status, findsOne, reason: "$why");
        expect(colorOf(status), colorOf(pill), reason: "$why");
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
      "a new chat is the plan, which takes no message",
      (tester) async {
        final t = await pumpPane(tester, out(WhyOut.noPlan));
        expect(find.text("Start your plan"), findsOneWidget);
        expect(
          tester.getSemantics(find.text("Start your plan")),
          matchesSemantics(label: "Start your plan", isHeader: true),
        );
        expect(find.text("lexe.bot runs on a plan."), findsNothing);
        expect(find.text(r"$25 a month", findRichText: true), findsOneWidget);
        expect(find.text("Cancel any time."), findsOneWidget);
        expect(find.text(welcome), findsNothing);
        expect(find.byType(Composer), findsNothing);

        // Arriving focuses nothing, so it sends no wake.
        expect(t.dispatched.whereType<FocusIntent>(), isEmpty);

        await tester.tap(find.widgetWithText(FilledButton, "Start the plan"));
        expect(
          t.dispatched.last,
          const PlanCheckoutIntent(method: PayMethod.card),
        );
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

    testWidgets("pays with Bitcoin in the card's place, and by card again, "
        "with focus kept on the one button", (tester) async {
      final t = await pumpPane(tester, out(WhyOut.noPlan, wallets: true));
      FocusNode focusOf(String label) =>
          Focus.of(tester.element(find.text(label)));
      final link = focusOf("Pay with Bitcoin instead")..requestFocus();
      await tester.pump();

      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      expect(find.byType(WalletCard), findsOneWidget);
      expect(find.text("Lexe"), findsOneWidget);
      expect(find.text("Start the plan"), findsNothing);
      expect(find.text("Start your plan"), findsOneWidget);
      expect(find.byType(CreditsPage), findsNothing);
      expect(focusOf("Pay by card instead"), same(link));
      expect(link.hasPrimaryFocus, isTrue);

      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      expect(find.byType(WalletCard), findsNothing);
      expect(
        find.widgetWithText(FilledButton, "Start the plan"),
        findsOneWidget,
      );
      expect(focusOf("Pay with Bitcoin instead"), same(link));
      expect(link.hasPrimaryFocus, isTrue);
      // No connection's flow was under way to end.
      expect(t.dispatched.whereType<DismissConnectIntent>(), isEmpty);
    });

    testWidgets("by card again, ends a connection's flow left under way", (
      tester,
    ) async {
      final t = await pumpPane(tester, out(WhyOut.noPlan, wallets: true));
      await tester.tap(find.text("Pay with Bitcoin instead"));
      await tester.pump();
      const starting = ConnectView(
        by: LexeConnectBy(),
        state: StartingConnectState(),
      );
      t.apply(
        CreditsUpdate(
          credits: out(WhyOut.noPlan, wallets: true, connect: starting),
        ),
      );
      await tester.pump();
      expect(find.text("Starting…"), findsOneWidget);

      await tester.tap(find.text("Pay by card instead"));
      await tester.pump();
      expect(t.dispatched.last, const DismissConnectIntent());
      expect(find.text("Starting…"), findsNothing);
    });

    testWidgets("pays from a wallet alone once it is connected", (
      tester,
    ) async {
      final t = await pumpPane(tester, out(WhyOut.noPlan, wallets: true));
      await tester.tap(find.text("Pay with Bitcoin instead"));
      await tester.pump();
      t.apply(
        CreditsUpdate(
          credits: out(WhyOut.noPlan, wallets: true, wallet: lexeWallet),
        ),
      );
      await tester.pump();
      final prompt = find.byType(PlanPrompt);
      expect(buttons(tester, within: prompt), [
        "Start the plan from wallet",
        "Pay by card instead",
      ]);
      await tester.tap(
        find.widgetWithText(FilledButton, "Start the plan from wallet"),
      );
      expect(
        t.dispatched.last,
        const PlanCheckoutIntent(method: PayMethod.wallet),
      );

      // By card again, each way there is, and no way back, as the wallet
      // shows there.
      await tester.tap(find.text("Pay by card instead"));
      await tester.pump();
      expect(buttons(tester, within: prompt), [
        "Start the plan",
        "Start the plan from wallet",
      ]);
    });

    testWidgets("hides the way to Bitcoin while Stripe's page is coming or "
        "open", (tester) async {
      const link = "Pay with Bitcoin instead";
      final t = await pumpPane(tester, out(WhyOut.noPlan, wallets: true));
      expect(find.text(link), findsOneWidget);
      for (final PaymentState state in [
        const StartingPaymentState(),
        const ReadyPaymentState(url: "https://pay", expiresAt: 0),
      ]) {
        final paying = PaymentView(
          purpose: PaymentPurpose.plan,
          method: PayMethod.card,
          price: r"$25",
          months: 1,
          state: state,
        );
        t.apply(
          CreditsUpdate(
            credits: out(WhyOut.noPlan, wallets: true, payment: paying),
          ),
        );
        await tester.pump();
        expect(find.text(link), findsNothing, reason: "$state");
      }
      expect(find.text("Waiting for Stripe…"), findsOneWidget);

      await tester.tap(find.widgetWithText(TextButton, "Cancel"));
      expect(t.dispatched.last, const DismissPaymentIntent());
      t.apply(CreditsUpdate(credits: out(WhyOut.noPlan, wallets: true)));
      await tester.pump();
      expect(find.text(link), findsOneWidget);
    });

    testWidgets("offers no Bitcoin where wallets are off", (tester) async {
      await pumpPane(tester, out(WhyOut.noPlan));
      expect(find.text("Pay with Bitcoin instead"), findsNothing);
    });

    testWidgets("a lapsed plan asks to come back, by card or Bitcoin", (
      tester,
    ) async {
      final t = await pumpPane(tester, out(WhyOut.lapsed, wallets: true));
      expect(find.text("Your plan has lapsed"), findsOneWidget);
      expect(find.text("Cancel any time."), findsNothing);
      expect(find.widgetWithText(OutlinedButton, r"Pay $50"), findsOneWidget);
      expect(find.byType(Composer), findsNothing);

      await tester.tap(find.text("Pay with Bitcoin instead"));
      await tester.pump();
      expect(find.byType(WalletCard), findsOneWidget);
      t.apply(
        CreditsUpdate(
          credits: out(WhyOut.lapsed, wallets: true, wallet: lexeWallet),
        ),
      );
      await tester.pump();
      expect(buttons(tester, within: find.byType(PlanPrompt)), [
        r"Pay $50 from wallet",
        "Pay by card instead",
      ]);
    });

    testWidgets("a phone shows the plan in the chats' place, and on a new "
        "chat", (tester) async {
      await pumpApp(tester, credits: out(WhyOut.noPlan), chats: false);
      expect(find.text("Start your plan"), findsOneWidget);
      expect(find.text("Your chats will show here."), findsNothing);

      await tester.tap(find.text("New chat"));
      await tester.pumpAndSettle();
      expect(find.text("Start your plan"), findsOneWidget);
      expect(find.byType(Composer), findsNothing);
    });

    testWidgets("an open chat keeps its composer, and says why it waits", (
      tester,
    ) async {
      final credits = out(WhyOut.lapsed);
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
      await tester.tap(find.widgetWithText(OutlinedButton, "See your credit"));
      await tester.pumpAndSettle();
      expect(
        find.descendant(
          of: find.byType(CreditsPage),
          matching: find.text(credits.whyOutMessage!),
        ),
        findsOneWidget,
      );
    });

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

      final t = await pumpPane(tester, out(WhyOut.noPlan));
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
      final launcher = RecordingLauncher();
      UrlLauncherPlatform.instance = launcher;
      final store = (await tester.runAsync(() async {
        final store = startFake("checkout_paid");
        await until(() => store.credits.value != null);
        return store;
      }))!;
      await pumpStore(tester, store);
      expect(find.text("Start your plan"), findsOneWidget);
      expect(
        find.text(r"$25 for your first two months", findRichText: true),
        findsOneWidget,
      );

      await tester.tap(find.widgetWithText(FilledButton, "Start the plan"));
      await tester.runAsync(() => until(() => launcher.opened.isNotEmpty));
      expect(launcher.opened.single, startsWith("https://checkout.invalid/"));
      await tester.runAsync(
        () => until(() => !store.credits.value!.outOfCredit),
      );
      await tester.pump();
      expect(find.text(welcome), findsOneWidget);
      expect(find.byType(Composer), findsOneWidget);
    });
  });

  group("used up", () {
    testWidgets("keeps the welcome and its composer, with the core's words", (
      tester,
    ) async {
      final credits = out(WhyOut.usedUp);
      await pumpPane(tester, credits);
      expect(find.text(welcome), findsOneWidget);
      expect(find.text(lead), findsNothing);
      expect(find.text(credits.whyOutMessage!), findsOneWidget);
      expect(
        find.widgetWithText(OutlinedButton, "See your credit"),
        findsOneWidget,
      );
      expect(find.byType(Composer), findsOneWidget);
      expect(find.text("Start your plan"), findsNothing);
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
      final credits = out(WhyOut.usedUp);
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

    testWidgets("a new chat is quiet, then the plan, and never composes", (
      tester,
    ) async {
      final t = await pumpPane(tester);
      expect(unread(), findsOneWidget);
      expect(find.text("Start your plan"), findsNothing);
      expect(find.byType(Composer), findsNothing);

      t.apply(CreditsUpdate(credits: out(WhyOut.noPlan)));
      await tester.pump();
      expect(find.text("Start your plan"), findsOneWidget);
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
              erases: false,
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
          (active(), [wake]),
        ];
        for (final (credits, buttons) in standings) {
          t.store.credits.value = credits;
          await tester.pump();
          final why = "$wake, ${credits?.whyOut}";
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
    final paying = out(
      WhyOut.noPlan,
      wallets: true,
      payment: const PaymentView(
        purpose: PaymentPurpose.plan,
        method: PayMethod.card,
        price: r"$25",
        months: 1,
        state: ReadyPaymentState(url: "https://pay", expiresAt: 0),
      ),
    );
    for (final (size, sizeName) in [
      (const Size(320, 568), "phone"),
      (wide, "wide"),
    ]) {
      for (final scale in [1.0, 2.0]) {
        for (final mode in [ThemeMode.light, ThemeMode.dark]) {
          testWidgets("fits the offer, the wait and the wallets: $sizeName, "
              "text x$scale, ${mode.name}", (tester) async {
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
                  // Wide, as a new chat shows it; on a phone, as the chats.
                  body: size == wide
                      ? ChatPane(store: t.store)
                      : ListView(
                          padding: const EdgeInsets.all(Space.s400),
                          children: [PlanPrompt(store: t.store)],
                        ),
                ),
              ),
            );
            await tester.pump();
            expect(find.text("Start your plan"), findsOneWidget);
            await expectLater(
              tester,
              meetsGuideline(labeledTapTargetGuideline),
            );

            t.apply(CreditsUpdate(credits: paying));
            await tester.pump();
            expect(find.text("Waiting for Stripe…"), findsOneWidget);

            t.apply(CreditsUpdate(credits: out(WhyOut.noPlan, wallets: true)));
            await tester.pump();
            final bitcoin = find.text("Pay with Bitcoin instead");
            await tester.ensureVisible(bitcoin);
            await tester.pump();
            await tester.tap(bitcoin);
            await tester.pump();
            expect(find.byType(WalletCard), findsOneWidget);
            expect(tester.takeException(), isNull);
            semantics.dispose();
          });
        }
      }
    }
  });
}
