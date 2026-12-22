// The lines under "While you're away": from hand-made settings, and from
// the fake's, over the real core, which Flutter's build hook builds.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        AsleepHomeState,
        CheckingDepositView,
        CreditsUpdate,
        CreditsView,
        DeletionView,
        DepositView,
        EarlierDepositView,
        ErrorKind,
        ErrorView,
        FailedHomeState,
        FailedNotKeptReason,
        HomeState,
        HomesUpdate,
        KeptDepositView,
        MethodsView,
        NeverOpenedNotKeptReason,
        NextComputer,
        NoCloudHomeDepositView,
        NoComputerHomeState,
        NotKeptDepositView,
        NotKeptReason,
        SettingsUpdate,
        SettingsView,
        WaitingNotKeptReason,
        WakeIntent,
        WakeStep,
        WakingHomeState,
        WhyOut,
        WorkingDeletionState,
        WorkingDepositView;
import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/settings.dart' show SettingsPage, depositLines;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/components.dart' show PartTitle;

import 'fake.dart';
import 'fixtures.dart'
    show TestStore, aboutNothing, cloudIn, sendAsk, unverified;

SettingsView settings(DepositView deposit, [List<int> earlier = const []]) =>
    SettingsView(
      modelFixed: false,
      mode: ApprovalMode.ask,
      send: sendAsk,
      memory: true,
      about: aboutNothing,
      deposit: deposit,
      earlierDeposits: [
        for (final expiresAt in earlier)
          EarlierDepositView(expiresAt: expiresAt),
      ],
      verification: unverified,
      version: "lexe.bot 0.1.2",
    );

NotKeptDepositView notKept(NotKeptReason reason) =>
    NotKeptDepositView(reason: reason);

/// The line for a cloud home that never opened on this device, up to where
/// it names the wake offered, if any.
const neverOpened =
    "Routines can't start Cloud until Cloud wakes once from this device. To "
    "wake Cloud, send Cloud a message";

void main() {
  group("depositLines", () {
    final now = DateTime.utc(2026, 11, 14, 12);
    // Dec 4, in unix seconds.
    final dec4 = DateTime.utc(2026, 12, 4, 12).millisecondsSinceEpoch ~/ 1000;

    List<String> lines(SettingsView settings) =>
        depositLines(settings, now: now);

    test("says what the copy lets lexe.cloud do", () {
      expect(lines(settings(KeptDepositView(expiresAt: dec4))), [
        "lexe.cloud holds Cloud's key until Dec 4, and can start Cloud for a "
            "routine while your devices are off.",
      ]);
      expect(lines(settings(const WorkingDepositView())), [
        "Giving Cloud's key to lexe.cloud…",
      ]);
      // Until the first check knows whether it may leave the copy, and
      // with no cloud home.
      expect(lines(settings(const CheckingDepositView())), isEmpty);
      expect(lines(settings(const NoCloudHomeDepositView())), isEmpty);
      expect(lines(settings(notKept(const NeverOpenedNotKeptReason()))), [
        "$neverOpened.",
      ]);
      const error = ErrorView(
        kind: ErrorKind.network,
        message: "No key service",
      );
      expect(
        lines(settings(notKept(const FailedNotKeptReason(error: error)))),
        ["Couldn't give Cloud's key to lexe.cloud. Reason: No key service"],
      );
      expect(lines(settings(notKept(const WaitingNotKeptReason()))), [
        "So that routines can start Cloud while your devices are off, this "
            "device gives Cloud's key to lexe.cloud, the service that runs "
            "Cloud, the next time this device reaches Cloud.",
      ]);
    });

    test("says each earlier copy", () {
      const earlier =
          "An earlier copy of Cloud's key stays with lexe.cloud until Dec 4. "
          "That copy can't be withdrawn.";
      final checking = settings(const CheckingDepositView(), [dec4]);
      expect(lines(checking), [earlier]);
      final kept = lines(
        settings(KeptDepositView(expiresAt: dec4), [dec4, dec4]),
      );
      expect(kept, hasLength(3));
      expect(kept.skip(1), [earlier, earlier]);
    });
  });

  group("the wake under the lines", () {
    /// Settings, signed in with the cloud home in `state` with `deletion`,
    /// the key not left for `reason`.
    Future<TestStore> open(
      WidgetTester tester,
      HomeState state, {
      NotKeptReason reason = const NeverOpenedNotKeptReason(),
      DeletionView? deletion,
    }) async {
      tester.view.physicalSize =
          const Size(800, 3000) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      final t = TestStore()..signIn();
      t.apply(HomesUpdate(homes: cloudIn(state, deletion: deletion)));
      t.apply(SettingsUpdate(settings: settings(notKept(reason))));
      await tester.pumpWidget(
        AppearanceScope(
          appearance: Appearance(ThemeMode.system),
          child: MaterialApp(
            theme: LxTheme.light(),
            home: SettingsPage(store: t.store, onChat: (_) {}),
          ),
        ),
      );
      await tester.pump();
      return t;
    }

    /// The buttons that say `label`: the one under the lines, then the
    /// cloud home's row's, further down.
    Finder offered(String label) => find.widgetWithText(OutlinedButton, label);

    testWidgets("wakes the cloud home that needs to open from here", (
      tester,
    ) async {
      final t = await open(tester, const AsleepHomeState());
      expect(find.text("$neverOpened, or press Wake now."), findsOneWidget);
      final wakes = offered("Wake now");
      expect(wakes, findsNWidgets(2));
      final under = wakes.first;
      final title = find.widgetWithText(PartTitle, "While you're away");
      expect(
        tester.getTopLeft(title).dy,
        lessThan(tester.getTopLeft(under).dy),
      );
      expect(
        tester.getTopLeft(under).dy,
        lessThan(tester.getTopLeft(find.text("Remember across chats")).dy),
      );
      await tester.tap(under);
      final woken = t.dispatched.whereType<WakeIntent>();
      expect(woken.map((wake) => wake.home), ["cloud"]);
    });

    testWidgets("offers the wake the home's row offers, by its label", (
      tester,
    ) async {
      const error = ErrorView(kind: ErrorKind.other, message: "No host");
      final t = await open(tester, const FailedHomeState(error: error));
      expect(find.text("$neverOpened, or press Try again."), findsOneWidget);
      expect(offered("Try again"), findsNWidgets(2));
      await tester.tap(offered("Try again").first);
      final woken = t.dispatched.whereType<WakeIntent>();
      expect(woken.map((wake) => wake.home), ["cloud"]);

      const deleted = NoComputerHomeState(
        deletedAt: 1_700_000_000,
        next: NextComputer.whenUsed,
      );
      await open(tester, deleted);
      expect(find.text("$neverOpened, or press Start now."), findsOneWidget);
      expect(offered("Start now"), findsNWidgets(2));
    });

    testWidgets("offers none while the row offers none, and asks for a "
        "message", (tester) async {
      /// Whether the lines ask for a message alone, and no wake is offered,
      /// as the row offers none.
      void asksForAMessage() {
        expect(find.text("$neverOpened."), findsOneWidget);
        for (final label in ["Wake now", "Try again", "Start now"]) {
          expect(offered(label), findsNothing);
        }
      }

      await open(tester, const WakingHomeState(step: WakeStep.booting));
      asksForAMessage();
      const withPlan = NoComputerHomeState(
        deletedAt: 1_700_000_000,
        next: NextComputer.withPlan,
      );
      await open(tester, withPlan);
      asksForAMessage();
      final t = await open(tester, const AsleepHomeState());
      final read = t.store.readCredit!;
      t.apply(
        CreditsUpdate(
          credits: CreditsView(
            balanceMicro: 0,
            balance: "0 credits",
            spendable: "0 credits",
            worth: r"1,000 credits are worth $1.",
            outOfCredit: true,
            whyOut: WhyOut.usedUp,
            plan: read.plan,
            can: read.can,
            offer: read.offer,
            methods: MethodsView(wallets: []),
          ),
        ),
      );
      await tester.pump();
      asksForAMessage();
    });

    testWidgets("offers none once the home needs no wake from here", (
      tester,
    ) async {
      const waiting = WaitingNotKeptReason();
      await open(tester, const AsleepHomeState(), reason: waiting);
      // The row's alone.
      expect(offered("Wake now"), findsOneWidget);
    });

    testWidgets("offers none for a home being removed, as its row", (
      tester,
    ) async {
      const removing = DeletionView(
        warning: "Gone for good",
        state: WorkingDeletionState(),
      );
      await open(tester, const AsleepHomeState(), deletion: removing);
      expect(find.text("$neverOpened."), findsOneWidget);
      expect(offered("Wake now"), findsNothing);
    });
  });

  group("the key with lexe.cloud on the fake", () {
    /// The fake in `scenario`, with every set of lines its settings showed,
    /// in order.
    Future<List<List<String>>> start(String scenario) async {
      final store = startFake(scenario);
      final shown = <List<String>>[];
      void show() {
        final settings = store.settings.value;
        if (settings == null) return;
        final lines = depositLines(settings);
        if (shown.isEmpty || !listEquals(shown.last, lines)) shown.add(lines);
      }

      store.settings.addListener(show);
      await until(() => shown.isNotEmpty);
      return shown;
    }

    final kept = startsWith("lexe.cloud holds Cloud's key until ");
    final earlier = startsWith(
      "An earlier copy of Cloud's key stays with "
      "lexe.cloud until ",
    );

    test("says the key kept", () async {
      final shown = await start("deposit_kept");
      expect(shown.first, [kept]);
    });

    test("says an earlier copy", () async {
      final shown = await start("deposit_earlier");
      expect(shown.first, [kept, earlier]);
    });

    test("says why the key isn't kept", () async {
      final shown = await start("deposit_failed");
      expect(shown.first, [
        startsWith("Couldn't give Cloud's key to lexe.cloud. Reason: "),
      ]);
    });

    test("waits for this device to leave it", () async {
      final shown = await start("signed_in");
      expect(shown.first, [
        "So that routines can start Cloud while your devices are off, this "
            "device gives Cloud's key to lexe.cloud, the service that runs "
            "Cloud, the next time this device reaches Cloud.",
      ]);
    });
  });
}
