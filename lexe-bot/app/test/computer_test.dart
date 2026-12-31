// A cloud home whose computer was deleted, or that has a new one: what each
// place says of it, what its tile offers, and that a desktop doesn't make the
// new computer by itself, on the fake.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ChatView,
        CronScheduleView,
        FocusIntent,
        HomeKind,
        HomeView,
        HomesUpdate,
        NextComputer,
        NoComputerHomeState,
        RunView,
        SaveRoutineIntent,
        WakingHomeState;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart'
    show ChatPane, NewChatWelcome, runStatus;
import 'package:lexe_bot/route/routines.dart' show RoutinesPage;
import 'package:lexe_bot/route/settings.dart' show homeNote;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/homes.dart' show HomeTile, homeStatus;

import 'fake.dart';
import 'fixtures.dart' show TestStore;

void main() {
  const deleted = r"^Cloud's computer was deleted on \w+ \d+(, \d{4})?\. ";
  const kept =
      r" Your chats are kept, but the deleted computer's files are "
      r"not\.$";
  const lead = "Ask about anything. Only you can read your chats and files.";

  bool isCloud(HomeView home) => home.kind == HomeKind.cloud;
  HomeView cloud(ClientStore store) => store.homes.value.firstWhere(isCloud);

  /// The fake in `scenario`, once it has read its settings, cloud home and
  /// credit. It starts outside the test's fake clock, which would hold its
  /// replies.
  Future<ClientStore> start(WidgetTester tester, String scenario) async {
    final started = await tester.runAsync(() async {
      final store = startFake(scenario);
      await until(
        () =>
            store.settings.value != null &&
            store.homes.value.any(isCloud) &&
            store.readCredit != null,
      );
      return store;
    });
    return started!;
  }

  Future<void> pump(WidgetTester tester, Widget child) => tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(body: child),
    ),
  );

  /// The cloud home's row as Settings shows it: its state, note, and the
  /// labels of its buttons.
  Future<List<String>> row(
    WidgetTester tester,
    ClientStore store, {
    VoidCallback? onCredits,
  }) async {
    final home = cloud(store);
    await pump(
      tester,
      HomeTile(
        home: home,
        credits: store.readCredit,
        note: homeNote(home),
        dispatch: store.dispatch,
        onPair: () {},
        onCredits: onCredits ?? () {},
        onUpdate: () {},
      ),
    );
    return find
        .descendant(
          of: find.byType(OutlinedButton),
          matching: find.byType(Text),
        )
        .evaluate()
        .map((element) => (element.widget as Text).data!)
        .toList();
  }

  /// The header of a chat its cloud home hasn't started: queued, or asked
  /// for.
  List<String?> waiting(ClientStore store) {
    final home = cloud(store);
    ChatView chat(RunView run, {bool pending = false}) => ChatView(
      id: "c",
      home: home.id,
      title: "Hi",
      run: run,
      modelQuiet: false,
      pending: pending,
      held: !pending,
      browser: false,
    );
    return [
      runStatus(chat(RunView.queued), home),
      runStatus(chat(RunView.idle, pending: true), home),
    ];
  }

  /// Saves a routine on the cloud home, and shows the routines once it
  /// waits for a device.
  Future<void> routines(WidgetTester tester, ClientStore store) async {
    store.dispatch(
      SaveRoutineIntent(
        home: cloud(store).id,
        schedule: const CronScheduleView(expr: "0 9 * * *", tz: "UTC"),
        prompt: "Water the plants",
        enabled: true,
        auto: false,
      ),
    );
    await tester.runAsync(
      () => until(
        () => store.routines.value.firstOrNull?.waitsForDevice ?? false,
      ),
    );
    await pump(tester, RoutinesPage(store: store, onChat: (_) {}));
  }

  testWidgets("a deleted computer comes back with the plan", (tester) async {
    final store = await start(tester, "computer_deleted");
    final home = cloud(store);
    expect(
      home.state,
      isA<NoComputerHomeState>().having(
        (state) => state.next,
        "next",
        NextComputer.withPlan,
      ),
    );

    // Settings says when it went, and that the plan brings a new one, which
    // its button leads to.
    var credits = 0;
    expect(await row(tester, store, onCredits: () => credits++), [
      "See your credit",
    ]);
    expect(find.text("No computer"), findsOneWidget);
    final sentence = homeNote(home)!;
    expect(
      sentence,
      matches("${deleted}A new computer comes with the plan\\.$kept"),
    );
    expect(find.text(sentence), findsOneWidget);
    await tester.tap(find.text("See your credit"));
    expect(credits, 1);

    // The new chat says why it is blocked and offers the plan.
    await pump(tester, NewChatWelcome(store: store));
    expect(
      find.text("Your plan has ended and your cloud computer is gone."),
      findsOne,
    );
    expect(find.text("See plan"), findsOne);
    expect(find.text("lexe.bot runs on a plan."), findsNothing);
    expect(find.text(lead), findsNothing);

    // A chat, and a routine, wait for the new computer.
    expect(waiting(store), everyElement("Waiting for Cloud's new computer"));
    await routines(tester, store);
    expect(find.text("Waiting for Cloud's new computer"), findsOneWidget);
  });

  testWidgets("a deleted computer starts when used", (tester) async {
    final store = await start(tester, "computer_deleted_active");
    final home = cloud(store);
    expect(
      home.state,
      isA<NoComputerHomeState>().having(
        (state) => state.next,
        "next",
        NextComputer.whenUsed,
      ),
    );

    expect(await row(tester, store), ["Start now"]);
    expect(find.text("No computer"), findsOneWidget);
    final sentence = homeNote(home)!;
    expect(
      sentence,
      matches(
        "${deleted}A new computer starts when you next use Cloud\\.$kept",
      ),
    );
    expect(find.text(sentence), findsOneWidget);

    await pump(tester, NewChatWelcome(store: store));
    expect(find.text(sentence), findsOneWidget);
    expect(find.text(lead), findsNothing);

    expect(waiting(store), everyElement("Waiting for Cloud's new computer"));
    await routines(tester, store);
    expect(find.text("Waiting for Cloud's new computer"), findsOneWidget);

    // "Start now" sends the wake, which makes the new computer.
    await row(tester, store);
    await tester.tap(find.text("Start now"));
    await tester.runAsync(
      () => until(() => cloud(store).state is WakingHomeState),
    );
  });

  testWidgets("a new computer says, in Settings only, what went with the "
      "one before", (tester) async {
    final store = await start(tester, "computer_new");
    final home = cloud(store);
    expect(home.state, isA<AsleepHomeState>());
    expect(homeStatus(home, store.readCredit), "Asleep");

    expect(await row(tester, store), ["Wake now"]);
    final line = homeNote(home)!;
    expect(
      line,
      matches(
        r"^Cloud has a new computer, so files from before \w+ \d+(, \d{4})? "
        r"are gone\.$",
      ),
    );
    expect(find.text(line), findsOneWidget);

    // The empty chat leads as for any home asleep, and a chat waits for it
    // by its name.
    await pump(tester, NewChatWelcome(store: store));
    expect(find.text(lead), findsOneWidget);
    expect(find.textContaining("new computer"), findsNothing);
    expect(waiting(store), everyElement("Waiting for Cloud"));
  });

  testWidgets(
    "a desktop doesn't focus the composer, which would start a deleted "
    "computer, by itself",
    (tester) async {
      /// Whether the chat pane focuses its composer by itself, on the homes
      /// of `scenario`.
      Future<bool> focuses(String scenario) async {
        final homes = (await start(tester, scenario)).homes.value;
        final t = TestStore()
          ..signIn()
          ..apply(HomesUpdate(homes: homes));
        await pump(tester, ChatPane(key: ValueKey(scenario), store: t.store));
        await tester.pump();
        return t.dispatched.whereType<FocusIntent>().isNotEmpty;
      }

      expect(await focuses("computer_deleted"), isFalse);
      expect(await focuses("computer_deleted_active"), isFalse);
      expect(await focuses("computer_new"), isTrue);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );
}
