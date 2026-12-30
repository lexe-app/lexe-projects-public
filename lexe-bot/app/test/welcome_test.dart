import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        ConnectFlowView,
        ConnectIntent,
        ConnectState,
        ConnectableProvider,
        ConnectableView,
        ConnectedConnectState,
        ConnectionProvider,
        DismissConnectionIntent,
        DrawnOpening,
        ErrorKind,
        ErrorUpdate,
        ErrorView,
        FailedConnectState,
        Grant,
        HaltedHomeState,
        HomeConnectView,
        HomeView,
        HomesUpdate,
        ModelView,
        ModelsUpdate,
        NewChatView,
        OpenConnectState,
        OpeningNewChatView,
        PrivacyLevelView,
        ReadyConnectableView,
        SendFromOpeningIntent,
        SendIntent,
        SessionUpdate,
        SettingsUpdate,
        SignedOutSessionView,
        StartingConnectState,
        TimedWords,
        WaitingNewChatView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/credits.dart' show timed;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/components.dart' show LxLogo;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/ghost.dart' show LxGhost;
import 'package:lexe_bot/widget/opening.dart' show ConnectLine, OpeningMessage;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'composer_test.dart' show settingsNaming;
import 'credit_views.dart' show creditsView, freeView;
import 'fixtures.dart';

/// A model that takes an effort.
const fast = ModelView(
  id: "fast",
  name: "Fast",
  default_: true,
  seesImages: false,
  efforts: ["high"],
  level: PrivacyLevelView.tee,
);

/// Lists [fast], with the settings read: a new chat then names its effort.
void nameEfforts(TestStore t) {
  t.apply(const ModelsUpdate(models: [fast]));
  t.apply(SettingsUpdate(settings: settingsNaming(null)));
}

/// The app in a wide window, signed in as `t`, at a new chat.
Future<void> pumpNewChat(WidgetTester tester, TestStore t) async {
  tester.view.physicalSize =
      const Size(1280, 800) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
}

const opening = OpeningNewChatView(
  greeting: "Hi Sam, I'm your agent. Nice to meet you.",
  paragraphs: [
    "I have a computer of my own.",
    "What would you rather not do yourself?",
  ],
  tasks: ["Compare robot vacuums", "Help me understand my blood tests"],
  connect: "Or connect your mail.",
);

final drawn = DrawnOpening(
  home: "cloud",
  greeting: opening.greeting,
  paragraphs: opening.paragraphs,
);

/// The fixtures' homes, where a new chat on the cloud home starts as
/// `newChat` says, and it can connect as `can` says.
List<HomeView> openingIn({
  ConnectableView? can,
  ConnectFlowView? flow,
  String? id,
  NewChatView newChat = opening,
}) {
  final [cloud, laptop] = homes;
  final opened = HomeView(
    id: id ?? cloud.id,
    kind: cloud.kind,
    name: cloud.name,
    selected: true,
    state: cloud.state,
    connections: const [],
    connectors: cloud.connectors,
    connect: HomeConnectView(can: can, flow: flow),
    newChat: newChat,
    files: cloud.files,
    memory: cloud.memory,
    secrets: cloud.secrets,
  );
  return [opened, laptop];
}

const canMail = ReadyConnectableView(
  providers: [
    ConnectableProvider(
      provider: ConnectionProvider.google,
      grants: [Grant.mail],
    ),
  ],
);

HomesUpdate flowAt(ConnectState state, {Grant grant = Grant.calendar}) =>
    HomesUpdate(
      homes: openingIn(
        can: canMail,
        flow: ConnectFlowView(
          provider: ConnectionProvider.google,
          grants: [grant],
          pasted: false,
          state: state,
        ),
      ),
    );

Future<void> chooseMail(WidgetTester tester) async {
  await tester.tap(find.text(opening.connect!));
  await tester.pump();
  final connect = find.widgetWithText(OutlinedButton, "Connect");
  await tester.ensureVisible(connect);
  await tester.tap(connect);
  await tester.pumpAndSettle();
}

Future<void> sendText(WidgetTester tester, String text) async {
  final box = find.descendant(
    of: find.byType(Composer),
    matching: find.byType(TextField),
  );
  await tester.enterText(box, text);
  await tester.pump();
  await tester.tap(find.byTooltip("Send"));
}

void main() {
  testWidgets("a new chat says it is private, and sends a suggestion as it "
      "reads", (tester) async {
    final t = TestStore()..signIn();
    await pumpNewChat(tester, t);
    expect(
      find.text("Ask about anything. Only you can read your chats and files."),
      findsOneWidget,
    );
    // The chips, top to bottom in this order.
    final tops = [
      for (final text in suggestions)
        tester.getTopLeft(find.widgetWithText(OutlinedButton, text)).dy,
    ];
    expect(tops, [...tops]..sort());

    // On the model picked for new chats.
    t.store.newChatModel.value = "fast";
    await tester.tap(find.text(suggestions[2]));
    expect(t.dispatched.last, SendIntent(text: suggestions[2], model: "fast"));
    // The next new chat's is the settings' again.
    expect(t.store.newChatModel.value, isNull);
  });

  testWidgets("a new chat on a computer says what lexe.bot does there", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    final homes = cloudIn(const AsleepHomeState(), selected: "laptop");
    t.apply(HomesUpdate(homes: homes));
    await pumpNewChat(tester, t);
    expect(
      find.text(
        "lexe.bot works here in the folders that Work laptop shares with it.",
      ),
      findsOneWidget,
    );
  });

  testWidgets("a halted home's new chat suggests nothing", (tester) async {
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: cloudIn(const HaltedHomeState(halt: halt))));
    await pumpNewChat(tester, t);
    expect(find.text("What should we do?"), findsOneWidget);
    for (final text in suggestions) {
      expect(find.text(text), findsNothing);
    }
  });

  testWidgets("an account's first chat starts from the agent's opening, "
      "which sends a task as it reads", (tester) async {
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: openingIn()));
    nameEfforts(t);
    await pumpNewChat(tester, t);
    // The greeting, after the ghost.
    expect(find.textContaining(opening.greeting), findsOneWidget);
    for (final paragraph in opening.paragraphs) {
      expect(find.text(paragraph), findsOneWidget);
    }
    // It says what the plain page's lead would.
    expect(find.text("What should we do?"), findsNothing);
    expect(find.textContaining("Only you can read your chats"), findsNothing);

    t.store.newChatModel.value = "fast";
    t.store.pickNewChatEffort("high");
    await tester.tap(find.text(opening.tasks[1]));
    expect(
      t.dispatched.last,
      SendFromOpeningIntent(
        opening: drawn,
        text: opening.tasks[1],
        model: "fast",
        effort: "high",
        namesEffort: true,
      ),
    );
    expect(t.store.newChatModel.value, isNull);
    expect(t.store.newChatEffort.value, isNull);
  });

  testWidgets("low daily credit leaves the draft in place", (tester) async {
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: openingIn()));
    await pumpNewChat(tester, t);
    final box = find.descendant(
      of: find.byType(Composer),
      matching: find.byType(TextField),
    );
    await tester.enterText(box, "Go on");
    const low = TimedWords(
      before: "10 of 100 free credits left today. They go back to 100 at ",
      at: 1794614400000,
      after: ".",
    );
    t.store.credits.value = creditsView(
      null,
      free: freeView("10 free credits left today", low: low),
    );
    await tester.pump();
    expect(find.text(timed(low)), findsOneWidget);
    expect(tester.widget<TextField>(box).controller!.text, "Go on");

    t.store.credits.value = creditsView(null, free: freeView("100 left"));
    await tester.pump();
    expect(find.text(timed(low)), findsNothing);
    expect(tester.widget<TextField>(box).controller!.text, "Go on");
  });

  testWidgets("a typed first message carries the opening and model", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: openingIn()));
    await pumpNewChat(tester, t);
    t.store.newChatModel.value = "fast";
    await sendText(tester, "Hello");
    expect(
      t.dispatched,
      contains(
        SendFromOpeningIntent(opening: drawn, text: "Hello", model: "fast"),
      ),
    );
  });

  testWidgets("a new chat waits, quiet, while the sync can't yet say it is "
      "the account's first", (tester) async {
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: openingIn(newChat: const WaitingNewChatView())));
    await pumpNewChat(tester, t);
    expect(find.bySemanticsLabel("Loading"), findsOneWidget);
    expect(find.text("What should we do?"), findsNothing);
    expect(find.byType(Composer), findsOneWidget);
    await sendText(tester, "Meanwhile");
    expect(t.dispatched, contains(const SendIntent(text: "Meanwhile")));

    t.apply(HomesUpdate(homes: openingIn()));
    await tester.pump();
    expect(find.bySemanticsLabel("Loading"), findsNothing);
    expect(find.textContaining(opening.greeting), findsOneWidget);
  });

  testWidgets("a narrow opening has one ghost and keeps the deployment tag", (
    tester,
  ) async {
    tester.view.physicalSize =
        const Size(320, 640) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    for (final (flavor, tag) in [
      ("staging", "Staging"),
      ("dev", "Dev"),
      ("prod", null),
      ("design", null),
    ]) {
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: SingleChildScrollView(
              padding: const EdgeInsets.all(24),
              child: OpeningMessage(opening: opening, flavor: flavor),
            ),
          ),
        ),
      );
      expect(tester.takeException(), isNull);
      expect(find.byType(LxGhost), findsOneWidget);
      expect(find.textContaining(opening.greeting), findsOneWidget);
      final logo = find.byType(LxLogo);
      if (tag == null) {
        expect(logo, findsNothing);
      } else {
        expect(tester.getSemantics(logo).label, "lexe.bot $tag");
        expect(tester.getRect(find.text(tag)).right, lessThanOrEqualTo(296));
      }
    }
  });

  testWidgets(
    "the connection wait wraps on a narrow phone at twice the text size",
    (tester) async {
      tester.view.physicalSize =
          const Size(320, 640) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: Padding(
              padding: const EdgeInsets.all(16),
              child: ConnectLine(
                home: openingIn().first,
                settings: null,
                line: opening.connect!,
                opening: drawn,
                picks: () => (model: null, effort: null, namesEffort: false),
                store: TestStore().store,
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text(opening.connect!));
      await tester.pump();
      final waiting = find.text("Checking what you can connect…");
      expect(waiting, findsOneWidget);
      expect(tester.takeException(), isNull);
      expect(tester.getRect(waiting).right, lessThanOrEqualTo(304));
    },
  );

  testWidgets("the opening's quiet line waits for what the home can connect", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: openingIn()));
    await pumpNewChat(tester, t);
    await tester.tap(find.text(opening.connect!));
    await tester.pump();
    expect(find.text("Checking what you can connect…"), findsOneWidget);

    t.apply(HomesUpdate(homes: openingIn(can: canMail)));
    await tester.pump();
    expect(find.text("Checking what you can connect…"), findsNothing);
    expect(find.text("Google"), findsOneWidget);
  });

  testWidgets("a completed Calendar flow still needs the mail invitation", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.apply(flowAt(const ConnectedConnectState()));
    await pumpNewChat(tester, t);
    expect(find.text("Google"), findsNothing);
    await chooseMail(tester);
    await tester.tap(find.text("Agree and continue"));
    expect(
      t.dispatched.last,
      ConnectIntent(
        home: "cloud",
        provider: ConnectionProvider.google,
        grants: const [Grant.mail],
        opening: drawn,
      ),
    );
  });

  testWidgets("the mail step stays open when an earlier error clears", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    const error = ErrorView(kind: ErrorKind.other, message: "Google is down");
    t.apply(flowAt(const FailedConnectState(error: error)));
    await pumpNewChat(tester, t);
    expect(find.text("Google"), findsNothing);
    await chooseMail(tester);
    expect(
      t.dispatched,
      contains(const DismissConnectionIntent(home: "cloud")),
    );
    t.apply(HomesUpdate(homes: openingIn(can: canMail)));
    await tester.pumpAndSettle();
    expect(find.text("Agree and continue"), findsOneWidget);
    await tester.tap(find.text("Agree and continue"));
    expect((t.dispatched.last as ConnectIntent).opening, drawn);
  });

  testWidgets("Calendar keeps Cancel, then gives way to the invitation", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    t.apply(flowAt(const StartingConnectState()));
    await pumpNewChat(tester, t);
    expect(find.text("Opening the sign-in…"), findsOneWidget);
    expect(find.text(opening.connect!), findsNothing);
    t.store.newChatModel.value = "fast";
    await tester.tap(find.text("Cancel"));
    expect(t.store.newChatModel.value, "fast");
    expect(t.dispatched.last, const DismissConnectionIntent(home: "cloud"));
    t.apply(flowAt(const ConnectedConnectState()));
    await tester.pump();
    expect(find.text(opening.connect!), findsOneWidget);
    expect(find.text("Google"), findsNothing);
  });

  testWidgets("a different home or greeting needs a new press", (tester) async {
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: openingIn(can: canMail)));
    await pumpNewChat(tester, t);
    final changed = OpeningNewChatView(
      greeting: "Hi Jo",
      paragraphs: opening.paragraphs,
      tasks: opening.tasks,
      connect: opening.connect,
    );
    for (final view in [opening, changed]) {
      await chooseMail(tester);
      final agree = tester.widget<FilledButton>(
        find.widgetWithText(FilledButton, "Agree and continue"),
      );
      t.apply(
        HomesUpdate(
          homes: openingIn(can: canMail, id: "other", newChat: view),
        ),
      );
      agree.onPressed!();
      expect(t.dispatched.whereType<ConnectIntent>(), isEmpty);
      await tester.pumpAndSettle();
      expect(find.text(opening.connect!), findsOneWidget);
      expect(find.text("Agree and continue"), findsNothing);
    }
  });

  const mailLink = "https://mail.invalid/sign-in";
  RecordingLauncher mockLauncher() {
    final original = UrlLauncherPlatform.instance;
    final launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
    addTearDown(() => UrlLauncherPlatform.instance = original);
    return launcher;
  }

  Future<void> openMail(WidgetTester tester, TestStore t) async {
    t.apply(flowAt(const StartingConnectState(), grant: Grant.mail));
    await tester.pump();
    final open = flowAt(
      OpenConnectState(
        link: mailLink,
        expiresAt: DateTime.now().millisecondsSinceEpoch ~/ 1000 + 600,
      ),
      grant: Grant.mail,
    );
    t.apply(open);
    t.apply(open);
    await tester.pump();
    expect(find.text("Copy sign-in link"), findsOneWidget);
  }

  testWidgets("a notice before Starting keeps the opening's approved launch", (
    tester,
  ) async {
    final launcher = mockLauncher();
    final copied = copies(tester);
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: openingIn(can: canMail)));
    await pumpNewChat(tester, t);
    await chooseMail(tester);
    await tester.tap(find.text("Agree and continue"));
    const notice = ErrorView(
      kind: ErrorKind.other,
      message: "Models unavailable",
    );
    t.apply(const ErrorUpdate(error: notice));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(SnackBar, notice.message), findsOneWidget);
    expect(find.text("Agree and continue"), findsNothing);
    expect(launcher.opened.isEmpty, isTrue);
    await openMail(tester, t);
    expect(
      launcher.opened.length == 1 && launcher.opened.single == mailLink,
      isTrue,
    );
    expect(copied.isEmpty, isTrue);
    expect(t.dispatched.whereType<ConnectIntent>().single.opening, drawn);
  });

  testWidgets("the opening's quiet line connects mail, for the first chat", (
    tester,
  ) async {
    final launcher = mockLauncher();
    final copied = copies(tester);
    const can = ReadyConnectableView(
      providers: [
        ConnectableProvider(
          provider: ConnectionProvider.google,
          grants: [Grant.mail, Grant.calendar, Grant.files],
        ),
        ConnectableProvider(
          provider: ConnectionProvider.dropbox,
          grants: [Grant.files],
        ),
      ],
    );
    final t = TestStore()..signIn();
    t.apply(HomesUpdate(homes: openingIn(can: can)));
    nameEfforts(t);
    await pumpNewChat(tester, t);
    await tester.tap(find.text(opening.connect!));
    await tester.pump();
    // The providers that connect mail, for mail alone.
    expect(find.text("Google"), findsOneWidget);
    expect(find.text("Dropbox"), findsNothing);
    await tester.tap(find.widgetWithText(OutlinedButton, "Connect"));
    await tester.pumpAndSettle();
    t.store.newChatModel.value = "fast";
    t.store.pickNewChatEffort("high");
    await tester.tap(find.text("Use another browser"));
    await tester.pump();
    await tester.tap(find.text("Agree and continue"));
    expect(
      t.dispatched.last,
      ConnectIntent(
        home: "cloud",
        provider: ConnectionProvider.google,
        grants: const [Grant.mail],
        opening: drawn,
        firstChatModel: "fast",
        firstChatEffort: "high",
        firstChatNamesEffort: true,
      ),
    );
    await openMail(tester, t);
    expect(launcher.opened.isEmpty, isTrue);
    expect(copied.isEmpty, isTrue);
    final copy = find.text("Copy sign-in link");
    await tester.ensureVisible(copy);
    await tester.tap(copy);
    await tester.pump();
    expect(copied.length == 1 && copied.single == mailLink, isTrue);
    expect(launcher.opened.isEmpty, isTrue);
    expect(t.dispatched.whereType<ConnectIntent>(), hasLength(1));
    // Agreeing alone (including a failed or cancelled flow) keeps the picks.
    expect(t.store.newChatPicks, (
      model: "fast",
      effort: "high",
      namesEffort: true,
    ));
    t.apply(
      flowAt(
        const FailedConnectState(
          error: ErrorView(kind: ErrorKind.other, message: "Declined"),
        ),
        grant: Grant.mail,
      ),
    );
    t.apply(HomesUpdate(homes: openingIn(can: can)));
    expect(t.store.newChatModel.value, "fast");
    t.apply(
      const SessionUpdate(
        session: SignedOutSessionView(signUpUnfinished: false),
      ),
    );
    expect(t.store.newChatModel.value, isNull);
  });
}
