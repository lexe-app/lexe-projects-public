// Connections to the user's mail and calendar: the agent's offer as its card
// shows it, and each home's connections as Settings shows them, in each
// state, from views and on the fake's scenarios; the step before a sign-in's
// words; a why's full stop; and opening or copying a sign-in link.

import 'dart:async' show Completer, ZoneSpecification, runZoned;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalMode,
        ApproveIntent,
        Block,
        BlocksUpdate,
        BrokenConnectionState,
        ConnectFlowView,
        ConnectIntent,
        ConnectState,
        ConnectableProvider,
        ConnectedConnectState,
        ConnectedConnectionState,
        ConnectedOfferState,
        ConnectionProvider,
        ConnectionState,
        ConnectionView,
        DeclinedOfferState,
        DisconnectIntent,
        DisconnectedConnectionState,
        DismissConnectionIntent,
        ErrorKind,
        ErrorView,
        ExpiredConnectState,
        FailedConnectState,
        Grant,
        HomeConnectView,
        HomeFilesView,
        HomeKind,
        HomeSecretsView,
        HomeView,
        HomesUpdate,
        Intent,
        MemoryView,
        MovedOnOfferState,
        NoCloudHomeDepositView,
        OfferBlockContent,
        OfferState,
        OpenChatIntent,
        OpenConnectState,
        PlainNewChatView,
        ReadyConnectableView,
        RecoveryCodeSessionView,
        RejectedConnectState,
        RunView,
        SendIntent,
        SendMode,
        SendView,
        SessionUpdate,
        SetSettingsIntent,
        SettingsView,
        StartingConnectState,
        UnavailableConnectableView,
        UnknownConnectionState,
        WaitingOfferState;
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/material.dart' hide ConnectionState, Intent;
import 'package:flutter/services.dart'
    show MethodCall, PlatformException, SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/connections.dart'
    show
        Disclosed,
        ProviderStep,
        chooses,
        disclosed,
        grantsLine,
        grantsPrompt,
        newAccount,
        offerLine,
        privacyPolicy,
        providerName,
        sentence,
        showsConnections,
        stepTitle;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, BlockView;
import 'package:lexe_bot/widget/connections.dart' show HomeConnections;
import 'package:lexe_bot/widget/opening.dart' show drawnOpening;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'carried_drafts_test.dart' show locked, other, ready;
import 'fake.dart';
import 'fixtures.dart'
    show
        RecordingLauncher,
        TestStore,
        aboutNothing,
        copies,
        homes,
        sendAsk,
        unverified;
import 'settings_fixture.dart'
    show back, openSettingsForTest, openSettingsRow, overviewSettings, press;

int get signInExpiry => DateTime.now().millisecondsSinceEpoch ~/ 1000 + 600;

const google = ConnectionProvider.google;
const microsoft = ConnectionProvider.microsoft;
const dropbox = ConnectionProvider.dropbox;

/// What a home connects at Google, at Microsoft and at Dropbox.
const atGoogle = ConnectableProvider(
  provider: google,
  grants: [Grant.mail, Grant.calendar, Grant.files],
);
const atMicrosoft = ConnectableProvider(
  provider: microsoft,
  grants: [Grant.mail, Grant.calendar, Grant.files],
);
const atDropbox = ConnectableProvider(provider: dropbox, grants: [Grant.files]);
const both = [atGoogle, atMicrosoft];

/// The fixtures' cloud home, or with `machine` its machine home, with
/// `connect` and `connections`.
HomeView cloud(
  HomeConnectView connect, {
  List<ConnectionView> connections = const [],
  bool machine = false,
}) {
  final home = machine ? homes.last : homes.first;
  return HomeView(
    id: home.id,
    kind: home.kind,
    name: home.name,
    selected: home.selected,
    state: home.state,
    connections: connections,
    connectors: const [],
    connect: connect,
    newChat: const PlainNewChatView(suggestions: []),
    files: const HomeFilesView(changesFiles: false, hasTrash: false),
    memory: const MemoryView(text: "", entries: [], len: 0, maxLen: 8000),
    secrets: const HomeSecretsView(kept: [], setsUses: false),
  );
}

/// What the agent may do with mail where the send setting asks, and in
/// `auto` mode where it doesn't, as the client writes them.
const String asksLine =
    "The agent can read your mail and write drafts, and always asks before it "
    "sends any mail.";
const String sendsLine =
    "The agent can read your mail and write drafts, and sends mail without "
    "asking you first. To have it ask, change this under \"Agent\" in "
    "Settings.";

/// The settings, whose send setting is at `mode` and says `mail` of
/// connected mail.
SettingsView settingsAt(SendMode mode, String mail) => SettingsView(
  modelFixed: false,
  mode: ApprovalMode.auto,
  send: SendView(
    mode: mode,
    label: sendAsk.label,
    detail: sendAsk.detail,
    mail: mail,
    confirm: sendAsk.confirm,
  ),
  memory: true,
  about: aboutNothing,
  deposit: const NoCloudHomeDepositView(),
  earlierDeposits: const [],
  verification: unverified,
  version: "lexe.bot 0.1.2",
);
final SettingsView asking = settingsAt(SendMode.ask, asksLine);
final SettingsView sending = settingsAt(SendMode.auto, sendsLine);

/// A flow that connects mail at Google, in `state`.
HomeConnectView flowIn(ConnectState state) => HomeConnectView(
  can: const ReadyConnectableView(providers: both),
  flow: ConnectFlowView(
    provider: google,
    grants: const [Grant.mail],
    pasted: false,
    state: state,
  ),
);

/// The fake's cloud home.
HomeView cloudOf(ClientStore store) =>
    store.homes.value.firstWhere((home) => home.kind == HomeKind.cloud);

/// The fake in `scenario`, once its cloud home is as the scenario starts it:
/// with its flow or its connections, or saying what it connects.
Future<ClientStore> startOn(WidgetTester tester, String scenario) async {
  final started = await tester.runAsync(() async {
    final store = startFake(scenario);
    await until(() {
      final home = store.homes.value
          .where((home) => home.kind == HomeKind.cloud)
          .firstOrNull;
      if (home == null) return false;
      return switch (scenario) {
        "connection_flow_open" => home.connect.flow != null,
        "mail_connected" || "connection_broken" => home.connections.isNotEmpty,
        _ => home.connect.can != null,
      };
    });
    return store;
  });
  return started!;
}

/// The actions of chat `a` in `store`.
BlockActions actionsOf(ClientStore store) => BlockActions(
  dispatch: store.dispatch,
  connections: store,
  send: (_) {},
  goOn: () {},
  picture: store.picture,
  attached: store.attached,
  report: store.reportReply,
  blocks: store.blocks,
  models: store.models,
  homes: store.homes,
  settings: store.settings,
  modelName: store.modelName,
  chat: "a",
  run: RunView.idle,
  onEdit: (_) {},
  onCredits: () {},
  onMemory: () {},
  onAbout: () {},
  onFile: (_, {folder = false}) {},
  onBrowser: ({required control}) {},
);

/// Shows `block` as the open chat shows it.
Future<void> pumpBlock(
  WidgetTester tester,
  ClientStore store,
  ValueListenable<Block> block,
) => tester.pumpWidget(
  MaterialApp(
    theme: LxTheme.light(),
    home: Scaffold(
      body: SingleChildScrollView(
        child: BlockView(block: block, actions: actionsOf(store), last: false),
      ),
    ),
  ),
);

/// Makes the view tall enough for Settings' step, which opens in place,
/// below what an 800 by 600 view shows.
void tallView(WidgetTester tester) {
  tester.view.physicalSize =
      const Size(800, 1600) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
}

/// What a line under the step's box says, bold part and all.
String lineText(Disclosed line) => "${line.before}${line.bold}${line.after}";

/// `provider`'s Connect, in Settings' list of providers.
Finder connectAt(ConnectionProvider provider) => find.byWidgetPredicate(
  (widget) =>
      widget is Text &&
      widget.semanticsLabel == "Connect a ${providerName(provider)} account",
);

/// An offer of `grant` on `home`, in `state`, naming `provider`,
/// with the lines `why` and `adds` under its title.
Block offerBlock({
  String call = "call",
  String home = "cloud",
  OfferState state = const WaitingOfferState(),
  Grant grant = Grant.mail,
  ConnectionProvider? provider,
  String? why,
  String? adds,
}) => Block(
  key: "offer",
  at: 1,
  content: OfferBlockContent(
    call: call,
    home: home,
    grant: grant,
    provider: provider,
    why: why,
    adds: adds,
    state: state,
  ),
);

void main() {
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  test("a why gets a full stop, unless it ends in one", () {
    expect(
      sentence("Cloud couldn't open your connected accounts"),
      "Cloud couldn't open your connected accounts.",
    );
    for (final said in ["Connect it again.", "Not again!", "Connect it?"]) {
      expect(sentence(said), said);
    }
  });

  group("the step before a sign-in", () {
    ProviderStep step({
      ConnectionProvider provider = google,
      List<Grant> grants = const [Grant.mail, Grant.calendar, Grant.files],
      String? again,
    }) => ProviderStep(provider: provider, grants: grants, again: again);

    test("is headed by the account it connects", () {
      expect(stepTitle(step()), "Connect a Google account");
      expect(
        stepTitle(step(provider: microsoft)),
        "Connect a Microsoft account",
      );
      expect(
        stepTitle(step(again: "user@example.com")),
        "Connect user@example.com again",
      );
    });

    test("asks what the agent can use where there is a choice", () {
      expect(chooses(step()), isTrue);
      expect(grantsPrompt(step()), "What can your agent use?");
    });

    test("says what it can use for an account again, and nothing over one "
        "grant", () {
      final again = step(
        again: "user@example.com",
        grants: const [Grant.mail, Grant.calendar],
      );
      expect(chooses(again), isFalse);
      expect(grantsPrompt(again), "What your agent can use");

      for (final one in [
        step(provider: dropbox, grants: const [Grant.files]),
        step(again: "user@example.com", grants: const [Grant.mail]),
      ]) {
        expect(chooses(one), isFalse);
        expect(grantsPrompt(one), isNull);
      }
    });

    test("lists a provider's grants in the order lists name them", () {
      expect(
        grantsLine(google, const [Grant.files, Grant.mail, Grant.calendar]),
        "Mail, calendar, Drive",
      );
      expect(
        grantsLine(microsoft, atMicrosoft.grants),
        "Mail, calendar, OneDrive",
      );
      expect(grantsLine(dropbox, atDropbox.grants), "Files");
    });
  });

  group("the offer's card", () {
    /// Shows an offer in `state`, naming `provider`, with the lines `why`
    /// and `adds`, and the cloud home's `connect`, once the settings came,
    /// which ask before a send.
    Future<TestStore> show(
      WidgetTester tester, {
      OfferState state = const WaitingOfferState(),
      Grant grant = Grant.mail,
      ConnectionProvider? provider,
      String? why,
      String? adds,
      HomeConnectView connect = const HomeConnectView(
        can: ReadyConnectableView(providers: both),
      ),
    }) async {
      final t = TestStore()..signIn();
      t.apply(HomesUpdate(homes: [cloud(connect), homes.last]));
      t.store.settings.value = asking;
      final block = ValueNotifier(
        offerBlock(
          state: state,
          grant: grant,
          provider: provider,
          why: why,
          adds: adds,
        ),
      );
      addTearDown(block.dispose);
      await pumpBlock(tester, t.store, block);
      return t;
    }

    Future<void> tap(WidgetTester tester, String label) async {
      await tester.tap(find.text(label));
      await tester.pump();
    }

    testWidgets("offers each of the home's providers, and Not now", (
      tester,
    ) async {
      final t = await show(tester);
      expect(find.text("Connect your mail"), findsOneWidget);
      expect(find.text(asksLine), findsOneWidget);
      expect(find.text("Continue with Microsoft"), findsOneWidget);

      await tap(tester, "Continue with Google");
      await tap(tester, "Agree and continue");
      await tap(tester, "Not now");
      expect(t.dispatched, [
        const ConnectIntent(
          home: "cloud",
          provider: google,
          grants: [Grant.mail],
        ),
        const ApproveIntent(chat: "a", call: "call", allow: false),
      ]);
    });

    testWidgets("says why it asks, and what it adds, under its title", (
      tester,
    ) async {
      const why = "To look for the Hatch order in ada@example.com";
      const adds = "ada@example.com is connected for calendar. This adds mail.";
      await show(tester, why: why, adds: adds);
      final lines = ["Connect your mail", why, adds, asksLine];
      final tops = [
        for (final line in lines) tester.getTopLeft(find.text(line)).dy,
      ];
      expect(tops, [...tops]..sort());
    });

    testWidgets("says of mail what the send setting allows, as it changes, "
        "and nothing until the settings come", (tester) async {
      final t = await show(tester);
      final settings = t.store.settings;
      Future<void> says(SettingsView? now, String? line) async {
        settings.value = now;
        await tester.pump();
        for (final each in [asksLine, sendsLine]) {
          expect(find.text(each), each == line ? findsOneWidget : findsNothing);
        }
      }

      Future<void> saysEach() async {
        await says(null, null);
        await says(sending, sendsLine);
        await says(asking, asksLine);
      }

      await saysEach();
      // The step's row under "Mail", in the card's line's place.
      await tap(tester, "Continue with Google");
      expect(find.text("Mail"), findsOneWidget);
      await saysEach();
    });

    testWidgets("offers the provider it names alone", (tester) async {
      final t = await show(tester, provider: microsoft);
      expect(find.text("Continue with Google"), findsNothing);
      await tap(tester, "Continue with Microsoft");
      await tap(tester, "Agree and continue");
      expect(t.dispatched, [
        const ConnectIntent(
          home: "cloud",
          provider: microsoft,
          grants: [Grant.mail],
        ),
      ]);
    });

    testWidgets("says what a calendar gives", (tester) async {
      await show(tester, grant: Grant.calendar);
      expect(find.text("Connect your calendar"), findsOneWidget);
      expect(
        find.text("The agent can read and change the events in your calendar."),
        findsOneWidget,
      );
    });

    testWidgets("offers files only where a connection can grant them", (
      tester,
    ) async {
      // An older home's Microsoft grants no files.
      const older = ConnectableProvider(
        provider: microsoft,
        grants: [Grant.mail, Grant.calendar],
      );
      final t = await show(
        tester,
        grant: Grant.files,
        connect: const HomeConnectView(
          can: ReadyConnectableView(providers: [atGoogle, older, atDropbox]),
        ),
      );
      expect(find.text("Connect your files"), findsOneWidget);
      expect(
        find.text(
          "The agent can find and read your files, and add new files, but "
          "never changes or deletes a file.",
        ),
        findsOneWidget,
      );
      expect(find.text("Continue with Google"), findsOneWidget);
      expect(find.text("Continue with Microsoft"), findsNothing);

      await tap(tester, "Continue with Dropbox");
      await tap(tester, "Agree and continue");
      expect(t.dispatched, [
        const ConnectIntent(
          home: "cloud",
          provider: dropbox,
          grants: [Grant.files],
        ),
      ]);
    });

    testWidgets("shows the step before the sign-in in the buttons' place, "
        "which sends nothing until agreed", (tester) async {
      final t = await show(tester);
      await tap(tester, "Continue with Google");
      expect(find.text("Connect a Google account"), findsOneWidget);
      // Only the browser choice has a checkbox.
      expect(find.text("Mail"), findsOneWidget);
      expect(tester.widget<Checkbox>(find.byType(Checkbox)).value, isFalse);
      expect(find.text("Use another browser"), findsOneWidget);
      expect(find.text("What your agent can use"), findsNothing);
      // The card's own line gives way to the step's, which says it first.
      for (final line in [asksLine, ...disclosed.map(lineText)]) {
        expect(find.text(line), findsOneWidget);
      }
      expect(find.text("Not now"), findsNothing);
      expect(find.textContaining("Continue with"), findsNothing);
      expect(t.dispatched, isEmpty);

      await tap(tester, "Privacy policy");
      expect(launcher.opened, [privacyPolicy]);
      expect(t.dispatched, isEmpty);

      await tap(tester, "Agree and continue");
      expect(t.dispatched, [
        const ConnectIntent(
          home: "cloud",
          provider: google,
          grants: [Grant.mail],
        ),
      ]);
    });

    testWidgets("consent stays with its chat offer and home", (tester) async {
      final t = TestStore()..signIn();
      const can = HomeConnectView(can: ReadyConnectableView(providers: both));
      t.apply(HomesUpdate(homes: [cloud(can), cloud(can, machine: true)]));
      final block = ValueNotifier(offerBlock());
      addTearDown(block.dispose);
      await pumpBlock(tester, t.store, block);

      for (final next in [
        offerBlock(call: "second"),
        offerBlock(call: "second", home: "laptop"),
      ]) {
        await tap(tester, "Continue with Google");
        await tap(tester, "Use another browser");
        final agree = tester.widget<FilledButton>(
          find.widgetWithText(FilledButton, "Agree and continue"),
        );
        block.value = next;
        agree.onPressed!();
        expect(t.dispatched, isEmpty);
        await tester.pump();
        agree.onPressed!();
        expect(find.text("Agree and continue"), findsNothing);
        expect(t.dispatched, isEmpty);
      }
    });

    testWidgets("goes back on Cancel, sending nothing", (tester) async {
      final t = await show(tester);
      await tap(tester, "Continue with Microsoft");
      final agree = tester.widget<FilledButton>(
        find.widgetWithText(FilledButton, "Agree and continue"),
      );
      await tester.tap(find.text("Cancel"));
      agree.onPressed!();
      await tester.pump();
      expect(find.text("Connect a Microsoft account"), findsNothing);
      expect(find.text("Not now"), findsOneWidget);
      expect(find.text("Continue with Google"), findsOneWidget);
      expect(find.text("Continue with Microsoft"), findsOneWidget);
      expect(t.dispatched, isEmpty);
    });

    testWidgets("scrolls the step's buttons into view as it opens", (
      tester,
    ) async {
      // A phone's height above its keyboard: the step opens past it.
      const height = 320.0;
      tester.view.physicalSize =
          const Size(390, height) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      final t = await show(tester);
      await tap(tester, "Continue with Google");
      await tester.pump();
      expect(find.text("Use another browser").hitTestable(), findsOneWidget);
      final agree = tester.getRect(find.text("Agree and continue"));
      expect(agree.bottom, lessThanOrEqualTo(height));

      await tap(tester, "Agree and continue");
      expect(t.dispatched, hasLength(1));
    });

    testWidgets("offers no provider this version doesn't know", (tester) async {
      await show(
        tester,
        connect: const HomeConnectView(
          can: ReadyConnectableView(
            providers: [
              atGoogle,
              ConnectableProvider(
                provider: ConnectionProvider.unknown,
                grants: [],
              ),
            ],
          ),
        ),
      );
      expect(find.text("Continue with Google"), findsOneWidget);
      expect(find.text("Continue with Another provider"), findsNothing);
    });

    testWidgets("offers none while the core doesn't know, and the home's "
        "why while it can't connect", (tester) async {
      await show(tester, connect: const HomeConnectView());
      expect(find.textContaining("Continue with"), findsNothing);
      expect(find.text("Not now"), findsOneWidget);

      await show(
        tester,
        connect: const HomeConnectView(
          can: UnavailableConnectableView(
            why: "Cloud couldn't open your connected accounts",
          ),
        ),
      );
      expect(
        find.text("Cloud couldn't open your connected accounts."),
        findsOneWidget,
      );
      expect(find.textContaining("Continue with"), findsNothing);
      expect(find.text("Not now"), findsOneWidget);
    });

    testWidgets("gives way to the flow while it starts or is open", (
      tester,
    ) async {
      await show(tester, connect: flowIn(const StartingConnectState()));
      expect(find.text("Opening the sign-in…"), findsOneWidget);
      expect(find.byType(OutlinedButton), findsNothing);
      expect(find.byType(FilledButton), findsNothing);

      final open = OpenConnectState(
        link: "https://sign-in.invalid/",
        expiresAt: signInExpiry,
      );
      final t = await show(tester, connect: flowIn(open));
      expect(find.text("Finish signing in at Google."), findsOneWidget);
      expect(find.text("Not now"), findsNothing);
      await tap(tester, "Open the sign-in");
      expect(launcher.opened.length, 1);
      await tap(tester, "Cancel");
      expect(t.dispatched, [const DismissConnectionIntent(home: "cloud")]);
    });

    testWidgets("says how a flow ended, and offers the providers again", (
      tester,
    ) async {
      await show(tester, connect: flowIn(const ExpiredConnectState()));
      expect(
        find.text(
          "The sign-in at Google took too long. Choose Google "
          "again to start over.",
        ),
        findsOneWidget,
      );
      expect(find.text("Continue with Google"), findsOneWidget);

      const error = ErrorView(
        kind: ErrorKind.other,
        message: "You said no at Google, so nothing was connected",
      );
      await show(
        tester,
        connect: flowIn(const FailedConnectState(error: error)),
      );
      expect(
        find.text("You said no at Google, so nothing was connected."),
        findsOneWidget,
      );
      expect(find.text("Continue with Google"), findsOneWidget);

      await show(tester, connect: flowIn(const RejectedConnectState()));
      expect(find.text("Google refused the sign-in."), findsOneWidget);
      expect(find.text("Continue with Google"), findsOneWidget);

      // A flow that connected another grant leaves the offer waiting.
      await show(tester, connect: flowIn(const ConnectedConnectState()));
      expect(find.text("Continue with Google"), findsOneWidget);
    });

    testWidgets("takes away how its flow ended as a step opens", (
      tester,
    ) async {
      const error = ErrorView(kind: ErrorKind.other, message: "Google is down");
      final t = await show(
        tester,
        connect: flowIn(const FailedConnectState(error: error)),
      );
      await tap(tester, "Continue with Google");
      expect(t.dispatched, [const DismissConnectionIntent(home: "cloud")]);
    });

    testWidgets("once answered, says how in one quiet line", (tester) async {
      const address = ConnectedOfferState(address: "user@example.com");
      await show(tester, state: address);
      expect(find.text("Connected user@example.com"), findsOneWidget);
      expect(find.byType(OutlinedButton), findsNothing);

      await show(tester, state: const DeclinedOfferState());
      expect(find.text("Not now"), findsOneWidget);
      expect(find.byType(OutlinedButton), findsNothing);

      await show(tester, state: const MovedOnOfferState());
      expect(find.text("Skipped"), findsOneWidget);
    });
  });

  group("the offer's card, on the fake", () {
    /// Shows a waiting offer of mail on `store`'s cloud home.
    Future<void> showOffer(WidgetTester tester, ClientStore store) async {
      final block = ValueNotifier(
        Block(
          key: "offer",
          at: 1,
          content: OfferBlockContent(
            call: "call",
            home: cloudOf(store).id,
            grant: Grant.mail,
            provider: null,
            why: null,
            adds: null,
            state: const WaitingOfferState(),
          ),
        ),
      );
      addTearDown(block.dispose);
      await pumpBlock(tester, store, block);
    }

    bool flowIs<T>(ClientStore store) =>
        cloudOf(store).connect.flow?.state is T;

    testWidgets("mail starts the first chat with the picks and consumes them", (
      tester,
    ) async {
      await tester.runAsync(() async {
        final store = startFake("first_chat");
        // With its models listed and its settings read, the picks name
        // their effort.
        await until(
          () =>
              drawnOpening(store.selectedHome) != null &&
              store.models.value.isNotEmpty &&
              store.settings.value?.loading == false,
        );
        final opening = drawnOpening(store.selectedHome)!;
        store.newChatModel.value = "glm-5.3";
        store.newChatEffort.value = (level: "high");
        final picks = store.newChatPicks;
        expect(picks, (model: "glm-5.3", effort: "high", namesEffort: true));
        store.dispatch(
          ConnectIntent(
            home: opening.home,
            provider: google,
            grants: const [Grant.mail],
            opening: opening,
            firstChatModel: picks.model,
            firstChatEffort: picks.effort,
            firstChatNamesEffort: picks.namesEffort,
          ),
        );
        await until(() => flowIs<OpenConnectState>(store));
        expect(store.newChatPicks, picks);
        await until(() => store.chat.value != null);
        expect(store.chat.value!.model, "glm-5.3");
        expect(store.chat.value!.effort, "high");
        expect(store.newChatModel.value, isNull);
        expect(store.newChatEffort.value, isNull);
        expect(launcher.opened, hasLength(1));
      });
    });

    testWidgets("connections_none: each provider, then the flow", (
      tester,
    ) async {
      final store = await startOn(tester, "connections_none");
      await showOffer(tester, store);
      expect(find.text("Continue with Google"), findsOneWidget);
      expect(find.text("Continue with Microsoft"), findsOneWidget);

      await tester.tap(find.text("Continue with Google"));
      await tester.pump();
      expect(find.text("Connect a Google account"), findsOneWidget);
      expect(cloudOf(store).connect.flow, isNull);
      expect(launcher.opened, isEmpty);

      await tester.tap(find.text("Agree and continue"));
      await waitFor(tester, () => flowIs<OpenConnectState>(store));
      expect(find.text("Finish signing in at Google."), findsOneWidget);
      expect(launcher.opened.length, 1);
    });

    /// Sends `intent`, then shows the open chat's offer once it is there.
    Future<ValueListenable<Block>> chatOffer(
      WidgetTester tester,
      ClientStore store,
      Intent intent,
    ) async {
      final key = await tester.runAsync(() async {
        store.dispatch(intent);
        String? offer() => store.blocks.keys
            .where(
              (key) => store.blocks[key].value.content is OfferBlockContent,
            )
            .firstOrNull;
        await until(() => offer() != null);
        return offer()!;
      });
      final block = store.blocks[key!];
      await pumpBlock(tester, store, block);
      return block;
    }

    /// The id of the chat that offer_waiting, offer_adding and send_auto
    /// seed, "Acme's invoice".
    Future<String> acmeChat(WidgetTester tester, ClientStore store) async {
      final id = await tester.runAsync(() async {
        await until(() => store.chats.value.isNotEmpty);
        return store.chats.value
            .firstWhere((chat) => chat.title == "Acme's invoice")
            .id;
      });
      return id!;
    }

    bool offerIs<T>(ValueListenable<Block> block) =>
        switch (block.value.content) {
          OfferBlockContent(:final state) => state is T,
          _ => false,
        };

    testWidgets("offer_waiting: the chat's offer, connected", (tester) async {
      final store = await startOn(tester, "offer_waiting");
      final chat = await acmeChat(tester, store);
      final block = await chatOffer(tester, store, OpenChatIntent(chat: chat));
      expect(find.text("Connect your mail"), findsOneWidget);

      await tester.tap(find.text("Continue with Google"));
      await tester.pump();
      await tester.tap(find.text("Agree and continue"));
      await waitFor(tester, () => offerIs<ConnectedOfferState>(block));
      expect(find.text("Connected user@example.com"), findsOneWidget);
    });

    testWidgets("send_auto: the offer's line follows both settings", (
      tester,
    ) async {
      final store = await startOn(tester, "send_auto");
      final chat = await acmeChat(tester, store);
      await chatOffer(tester, store, OpenChatIntent(chat: chat));
      const why = "To find Acme's invoice in your work mail";
      expect(find.text(why), findsOneWidget);
      expect(find.text(sendsLine), findsOneWidget);

      Future<void> set(ApprovalMode mode, SendMode send) async {
        final now = store.settings.value!;
        store.dispatch(
          SetSettingsIntent(
            model: now.model,
            modelFixed: now.modelFixed,
            mode: mode,
            send: send,
            memory: now.memory,
          ),
        );
        await waitFor(tester, () {
          final now = store.settings.value!;
          return now.mode == mode && now.send.mode == send;
        });
      }

      await set(ApprovalMode.ask, SendMode.auto);
      expect(find.text(sendsLine), findsNothing);
      expect(
        find.text(
          "The agent can read your mail and write drafts. It asks before it "
          "sends mail in a chat, but not in a routine that goes ahead without "
          "asking. To have it always ask, change this under \"Agent\" in "
          "Settings.",
        ),
        findsOneWidget,
      );
      await set(ApprovalMode.ask, SendMode.ask);
      expect(find.text(asksLine), findsOneWidget);
    });

    testWidgets("offer_adding: why, and what it adds", (tester) async {
      final store = await startOn(tester, "offer_adding");
      final chat = await acmeChat(tester, store);
      await chatOffer(tester, store, OpenChatIntent(chat: chat));
      expect(
        find.text("To find Acme's invoice in user@example.com"),
        findsOneWidget,
      );
      expect(
        find.text(
          "user@example.com is connected for calendar. This adds mail.",
        ),
        findsOneWidget,
      );
      expect(find.text("Continue with Google"), findsOneWidget);
      expect(find.text("Continue with Microsoft"), findsNothing);
    });

    testWidgets("offer_waiting: a message moves past it, Skipped", (
      tester,
    ) async {
      final store = await startOn(tester, "offer_waiting");
      final chat = await acmeChat(tester, store);
      final block = await chatOffer(tester, store, OpenChatIntent(chat: chat));
      expect(find.text("Connect your mail"), findsOneWidget);

      store.dispatch(SendIntent(chat: chat, text: "Never mind that"));
      await waitFor(tester, () => offerIs<MovedOnOfferState>(block));
      expect(find.text("Skipped"), findsOneWidget);
      expect(find.text("Connect your mail"), findsNothing);
    });

    testWidgets("connection_broken: the offer waits, then connected again", (
      tester,
    ) async {
      final store = await startOn(tester, "connection_broken");
      final broken = cloudOf(store).connections.single.id;
      final block = await chatOffer(
        tester,
        store,
        const SendIntent(text: "Find Acme's invoice in my mail"),
      );
      expect(find.text("Connect your mail"), findsOneWidget);

      await tester.tap(find.text("Continue with Google"));
      await tester.pump();
      await tester.tap(find.text("Agree and continue"));
      await waitFor(tester, () => offerIs<ConnectedOfferState>(block));
      expect(find.text("Connected user@example.com"), findsOneWidget);
      final connection = cloudOf(store).connections.single;
      expect(connection.id, broken);
      expect(connection.state, isA<ConnectedConnectionState>());
    });

    testWidgets("connection_flow_open: the open flow", (tester) async {
      final store = await startOn(tester, "connection_flow_open");
      await showOffer(tester, store);
      expect(find.text("Finish signing in at Google."), findsOneWidget);
      expect(find.text("Open the sign-in"), findsOneWidget);
    });

    testWidgets("connections_unavailable: why, and Not now", (tester) async {
      final store = await startOn(tester, "connections_unavailable");
      await showOffer(tester, store);
      expect(
        find.text("Cloud couldn't open your connected accounts."),
        findsOneWidget,
      );
      expect(find.textContaining("Continue with"), findsNothing);
      expect(find.text("Not now"), findsOneWidget);
    });

    testWidgets("connection_fails: why, and the providers again", (
      tester,
    ) async {
      final store = await startOn(tester, "connection_fails");
      await showOffer(tester, store);
      await tester.tap(find.text("Continue with Google"));
      await tester.pump();
      await tester.tap(find.text("Agree and continue"));
      await waitFor(tester, () => flowIs<FailedConnectState>(store));
      expect(
        find.text("You said no at Google, so nothing was connected."),
        findsOneWidget,
      );
      expect(find.text("Continue with Google"), findsOneWidget);
    });

    testWidgets("connection_expires: expired, and the providers again", (
      tester,
    ) async {
      final store = await startOn(tester, "connection_expires");
      await showOffer(tester, store);
      await tester.tap(find.text("Continue with Google"));
      await tester.pump();
      await tester.tap(find.text("Agree and continue"));
      await waitFor(tester, () => flowIs<ExpiredConnectState>(store));
      expect(
        find.text(
          "The sign-in at Google took too long. Choose Google "
          "again to start over.",
        ),
        findsOneWidget,
      );
      expect(find.text("Continue with Google"), findsOneWidget);
    });
  });

  group("Settings' connections", () {
    const ready = HomeConnectView(can: ReadyConnectableView(providers: both));

    /// A connection of the user's mail at Google, in `state`.
    ConnectionView mail(
      ConnectionState state, {
      ConnectionProvider provider = google,
      List<String> alsoOn = const [],
      String? revokeAt,
    }) => ConnectionView(
      id: "conn",
      provider: provider,
      address: "user@example.com",
      grants: const [Grant.mail],
      state: state,
      alsoOn: alsoOn,
      revokeAt: revokeAt,
    );

    /// Shows `home`'s connections, beside `settings`, else those that ask
    /// before a send, and gives what they send.
    Future<List<Intent>> show(
      WidgetTester tester,
      HomeView home, {
      SettingsView? settings,
    }) async {
      tallView(tester);
      final t = TestStore()..signIn();
      t.apply(HomesUpdate(homes: [home]));
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: ListView(
              children: [
                HomeConnections(
                  home: home,
                  settings: settings ?? asking,
                  store: t.store,
                ),
              ],
            ),
          ),
        ),
      );
      return t.dispatched;
    }

    Future<void> tap(WidgetTester tester, String label) async {
      await tester.tap(find.text(label).last);
      await tester.pumpAndSettle();
    }

    /// Taps `provider`'s Connect.
    Future<void> open(WidgetTester tester, ConnectionProvider provider) async {
      await tester.tap(connectAt(provider));
      await tester.pumpAndSettle();
    }

    /// Whether each of `labels` is ticked in the open step, or null for one
    /// with no tick.
    Map<String, bool?> ticked(WidgetTester tester, List<String> labels) => {
      for (final label in labels)
        label: switch (find.descendant(
          of: find
              .ancestor(of: find.text(label), matching: find.byType(Row))
              .first,
          matching: find.byType(Checkbox),
        )) {
          final tick when tick.evaluate().isNotEmpty =>
            tester.widget<Checkbox>(tick.first).value,
          _ => null,
        },
    };

    /// The steps' box, around the row that says `row`.
    Rect boxOf(WidgetTester tester, String row) => tester.getRect(
      find.ancestor(of: find.text(row), matching: find.byType(Material)).first,
    );

    testWidgets("a connection: its provider and grants, and Disconnect, "
        "which asks first", (tester) async {
      final connection = mail(
        const ConnectedConnectionState(),
        alsoOn: ["Work laptop"],
      );
      final sent = await show(tester, cloud(ready, connections: [connection]));
      expect(find.text("user@example.com"), findsOneWidget);
      expect(find.text("Google · Mail"), findsOneWidget);

      await tap(tester, "Disconnect");
      expect(find.text("Disconnect user@example.com?"), findsOneWidget);
      expect(
        find.text(
          "lexe.bot loses access to user@example.com at Google. Chats and "
          "routines can't use the account until you connect the account again.",
        ),
        findsOneWidget,
      );
      expect(
        find.text(
          "Google ends access for the whole account, so Work laptop loses "
          "access too.",
        ),
        findsOneWidget,
      );
      await tap(tester, "Cancel");
      expect(sent, isEmpty);

      await tap(tester, "Disconnect");
      await tester.tap(find.widgetWithText(FilledButton, "Disconnect"));
      await tester.pumpAndSettle();
      expect(sent, [const DisconnectIntent(home: "cloud", connection: "conn")]);
    });

    testWidgets("a Microsoft connection's Disconnect says Microsoft keeps "
        "lexe.bot", (tester) async {
      final connection = mail(
        const ConnectedConnectionState(),
        provider: microsoft,
      );
      await show(tester, cloud(ready, connections: [connection]));

      await tap(tester, "Disconnect");
      expect(
        find.text(
          "lexe.bot loses access to user@example.com. Chats and routines can't "
          "use the account until you connect the account again.",
        ),
        findsOneWidget,
      );
      expect(
        find.text(
          "Microsoft lists lexe.bot until you remove lexe.bot at "
          "Microsoft.",
        ),
        findsOneWidget,
      );
    });

    testWidgets("broken: why, and Connect again beside Disconnect", (
      tester,
    ) async {
      final broken = ConnectionView(
        id: "conn",
        provider: microsoft,
        address: "user@outlook.com",
        grants: const [Grant.mail, Grant.calendar],
        state: const BrokenConnectionState(
          why:
              "Microsoft no longer accepts lexe.bot's access to this account, "
              "so connect the account again",
        ),
        alsoOn: const [],
      );
      final sent = await show(tester, cloud(ready, connections: [broken]));
      expect(find.text("Microsoft · Mail and calendar"), findsOneWidget);
      expect(
        find.text(
          "Microsoft no longer accepts lexe.bot's access to this account, so "
          "connect the account again.",
        ),
        findsOneWidget,
      );
      expect(find.text("Disconnect"), findsOneWidget);
      await tap(tester, "Connect again");
      expect(find.text("Connect user@outlook.com again"), findsOneWidget);
      expect(find.text("What your agent can use"), findsOneWidget);
      // Its own grants, which the user doesn't tick.
      expect(ticked(tester, ["Mail", "Calendar"]), {
        "Mail": null,
        "Calendar": null,
      });
      for (final line in [
        asksLine,
        offerLine(Grant.calendar, null)!,
        ...disclosed.map(lineText),
      ]) {
        expect(find.text(line), findsOneWidget);
      }
      expect(sent, isEmpty);
      await tap(tester, "Agree and continue");
      expect(sent, [
        const ConnectIntent(
          home: "cloud",
          provider: microsoft,
          grants: [Grant.mail, Grant.calendar],
        ),
      ]);
    });

    testWidgets("Connect again only while the home can start its flow", (
      tester,
    ) async {
      final broken = mail(
        const BrokenConnectionState(
          why: "Microsoft no longer accepts lexe.bot's access to this account",
        ),
        provider: microsoft,
      );
      Future<void> showWith(HomeConnectView connect) =>
          show(tester, cloud(connect, connections: [broken]));
      void offers({required bool again}) {
        expect(
          find.text("Connect again"),
          again ? findsOneWidget : findsNothing,
        );
        expect(find.text("Disconnect"), findsOneWidget);
      }

      await showWith(ready);
      offers(again: true);

      // Not at a provider the home doesn't connect at now.
      await showWith(
        const HomeConnectView(can: ReadyConnectableView(providers: [atGoogle])),
      );
      offers(again: false);
      await showWith(
        const HomeConnectView(
          can: UnavailableConnectableView(
            why: "Cloud couldn't open your connected accounts",
          ),
        ),
      );
      offers(again: false);

      // Not while a flow starts or is open, and again once it ended.
      await showWith(flowIn(const StartingConnectState()));
      offers(again: false);
      final open = OpenConnectState(
        link: "https://sign-in.invalid/",
        expiresAt: signInExpiry,
      );
      await showWith(flowIn(open));
      offers(again: false);
      await showWith(flowIn(const ExpiredConnectState()));
      offers(again: true);
    });

    testWidgets("offers no provider this version doesn't know, but shows "
        "a connection to one", (tester) async {
      const unknown = ConnectionProvider.unknown;
      const can = HomeConnectView(
        can: ReadyConnectableView(
          providers: [
            atGoogle,
            ConnectableProvider(provider: unknown, grants: []),
          ],
        ),
      );
      final connection = mail(
        const ConnectedConnectionState(),
        provider: unknown,
      );
      await show(tester, cloud(can, connections: [connection]));
      expect(connectAt(google), findsOneWidget);
      expect(connectAt(unknown), findsNothing);
      expect(find.text("Another provider · Mail"), findsOneWidget);
      expect(find.text("Disconnect"), findsOneWidget);
    });

    testWidgets("disconnected, revoked or not, and unknown", (tester) async {
      Future<void> showIn(ConnectionState state, {String? revokeAt}) => show(
        tester,
        cloud(
          ready,
          connections: [mail(state, provider: microsoft, revokeAt: revokeAt)],
        ),
      );

      await showIn(const DisconnectedConnectionState(revoked: true));
      expect(find.text("Disconnected"), findsOneWidget);
      expect(find.text("Disconnect"), findsNothing);

      const live = "https://account.live.com/consent/Manage";
      await showIn(
        const DisconnectedConnectionState(revoked: false),
        revokeAt: live,
      );
      expect(
        find.text(
          "lexe.bot no longer has access, but Microsoft may still list "
          "lexe.bot:",
        ),
        findsOneWidget,
      );
      await tap(tester, "Remove lexe.bot at Microsoft");
      expect(launcher.opened, [live]);

      await showIn(const DisconnectedConnectionState(revoked: false));
      expect(
        find.text(
          "lexe.bot no longer has access, but Microsoft may still list "
          "lexe.bot.",
        ),
        findsOneWidget,
      );
      expect(find.textContaining("Remove lexe.bot at"), findsNothing);

      await showIn(const UnknownConnectionState());
      expect(
        find.text("Update lexe.bot to see this connection."),
        findsOneWidget,
      );
    });

    testWidgets("Settings keeps consent with its home on reorder and removal", (
      tester,
    ) async {
      final t = TestStore()..signIn();
      final a = cloud(ready);
      final b = cloud(ready, machine: true);
      t.apply(HomesUpdate(homes: [a, b]));
      t.apply(
        overviewSettings(
          rows: [
            rs.SettingsRow(
              item: rs.ConnectServiceSettingsItem(homes: [a.id, b.id]),
              label: "Connect a service",
            ),
          ],
        ),
      );
      await openSettingsForTest(
        tester,
        t.store,
        setting: "Connect a service",
        size: const Size(390, 844),
      );
      await openSettingsRow(tester, a.name);
      final googleButton = connectAt(google).first;
      await tester.ensureVisible(googleButton);
      await tester.pumpAndSettle();
      await tester.tap(googleButton);
      await tester.pumpAndSettle();
      final browser = find.text("Use another browser");
      await tester.ensureVisible(browser);
      await tester.pumpAndSettle();
      await tap(tester, "Use another browser");

      t.apply(HomesUpdate(homes: [b, a]));
      await tester.pumpAndSettle();
      final owner = find.ancestor(
        of: browser,
        matching: find.byType(HomeConnections),
      );
      expect(tester.widget<HomeConnections>(owner).home.id, a.id);
      final choice = find.ancestor(
        of: browser,
        matching: find.byType(CheckboxListTile),
      );
      expect(tester.widget<CheckboxListTile>(choice).value, isTrue);

      t.apply(HomesUpdate(homes: [a, b]));
      await tester.pump();
      final agree = tester.widget<FilledButton>(
        find.widgetWithText(FilledButton, "Agree and continue"),
      );
      t.apply(HomesUpdate(homes: [b]));
      agree.onPressed!();
      await tester.pump();
      expect(browser, findsNothing);
      await press(tester, back);
      await openSettingsRow(tester, b.name);
      expect(connectAt(google), findsOneWidget);
      expect(t.dispatched.whereType<ConnectIntent>(), isEmpty);
    });

    testWidgets("the list: a row per provider, with what it connects", (
      tester,
    ) async {
      const all = HomeConnectView(
        can: ReadyConnectableView(providers: [...both, atDropbox]),
      );
      await show(tester, cloud(all));
      expect(find.text(newAccount), findsOneWidget);
      for (final (provider, line) in [
        (google, "Mail, calendar, Drive"),
        (microsoft, "Mail, calendar, OneDrive"),
        (dropbox, "Files"),
      ]) {
        expect(find.text(providerName(provider)), findsOneWidget);
        expect(find.text(line), findsOneWidget);
        expect(connectAt(provider), findsOneWidget);
      }
      expect(find.byType(Checkbox), findsNothing);
    });

    testWidgets("a provider's step: its grants ticked but its drive, and at "
        "least one", (tester) async {
      const all = HomeConnectView(
        can: ReadyConnectableView(providers: [...both, atDropbox]),
      );
      final sent = await show(tester, cloud(all));
      await open(tester, google);
      expect(ticked(tester, ["Mail", "Calendar", "Drive"]), {
        "Mail": true,
        "Calendar": true,
        "Drive": false,
      });
      await tap(tester, "Agree and continue");

      await open(tester, microsoft);
      await tap(tester, "Calendar");
      await tap(tester, "Agree and continue");
      await open(tester, google);
      await tap(tester, "Drive");
      await tap(tester, "Agree and continue");

      // One grant needs no tick, nor a heading.
      await open(tester, dropbox);
      expect(find.text("What your agent can use"), findsNothing);
      expect(ticked(tester, ["Files"]), {"Files": null});
      await tap(tester, "Agree and continue");

      // The step opens again as it was ticked.
      await open(tester, microsoft);
      expect(ticked(tester, ["Mail", "Calendar", "OneDrive"]), {
        "Mail": true,
        "Calendar": false,
        "OneDrive": false,
      });
      await tap(tester, "OneDrive");
      await tap(tester, "Agree and continue");
      expect(sent, [
        const ConnectIntent(
          home: "cloud",
          provider: google,
          grants: [Grant.mail, Grant.calendar],
        ),
        const ConnectIntent(
          home: "cloud",
          provider: microsoft,
          grants: [Grant.mail],
        ),
        const ConnectIntent(
          home: "cloud",
          provider: google,
          grants: [Grant.mail, Grant.calendar, Grant.files],
        ),
        const ConnectIntent(
          home: "cloud",
          provider: dropbox,
          grants: [Grant.files],
        ),
        const ConnectIntent(
          home: "cloud",
          provider: microsoft,
          grants: [Grant.mail, Grant.files],
        ),
      ]);

      await open(tester, microsoft);
      await tap(tester, "Mail");
      await tap(tester, "OneDrive");
      final agree = find.widgetWithText(FilledButton, "Agree and continue");
      expect(tester.widget<FilledButton>(agree).onPressed, isNull);
    });

    testWidgets("the step before the sign-in: in the list's place, under the "
        "same heading and in the same box, until Cancel", (tester) async {
      final sent = await show(tester, cloud(ready));
      final heading = tester.getRect(find.text(newAccount));
      final box = boxOf(tester, "Google");
      await open(tester, google);

      // Only the words change.
      expect(find.text(newAccount), findsNothing);
      expect(tester.getRect(find.text("Connect a Google account")), heading);
      final step = boxOf(tester, "What can your agent use?");
      expect((step.top, step.left, step.right), (box.top, box.left, box.right));
      expect(connectAt(google), findsNothing);

      for (final line in [
        asksLine,
        offerLine(Grant.calendar, null)!,
        offerLine(Grant.files, null)!,
        ...disclosed.map(lineText),
      ]) {
        expect(find.text(line), findsOneWidget);
      }
      await tap(tester, "Privacy policy");
      expect(launcher.opened, [privacyPolicy]);
      expect(sent, isEmpty);

      await tap(tester, "Cancel");
      expect(find.text("Connect a Google account"), findsNothing);
      expect(tester.getRect(find.text(newAccount)), heading);
      expect(boxOf(tester, "Google"), box);
      expect(sent, isEmpty);
    });

    testWidgets("the step says of mail what the send setting allows", (
      tester,
    ) async {
      await show(tester, cloud(ready), settings: sending);
      await open(tester, google);
      expect(find.text(sendsLine), findsOneWidget);
      expect(find.text(asksLine), findsNothing);
    });

    testWidgets("an older home's step: mail and calendar, and no Drive", (
      tester,
    ) async {
      const older = HomeConnectView(
        can: ReadyConnectableView(
          providers: [
            ConnectableProvider(
              provider: google,
              grants: [Grant.mail, Grant.calendar],
            ),
          ],
        ),
      );
      await show(tester, cloud(older));
      expect(find.text("Mail, calendar"), findsOneWidget);
      await open(tester, google);
      expect(ticked(tester, ["Mail", "Calendar"]), {
        "Mail": true,
        "Calendar": true,
      });
      expect(find.text("Drive"), findsNothing);
    });

    test("show in Settings once a home has a connection or a flow, or said "
        "what it can connect", () {
      expect(showsConnections(cloud(const HomeConnectView())), isFalse);
      expect(showsConnections(cloud(ready)), isTrue);
      expect(
        showsConnections(cloud(flowIn(const StartingConnectState()))),
        isTrue,
      );
      final connected = mail(const ConnectedConnectionState());
      expect(
        showsConnections(
          cloud(const HomeConnectView(), connections: [connected]),
        ),
        isTrue,
      );
    });

    testWidgets("what a home can connect, or a line saying it can't", (
      tester,
    ) async {
      // While the core doesn't know, nothing.
      const nothing = "Cloud can't connect mail, calendar or files.";
      for (final machine in [false, true]) {
        await show(tester, cloud(const HomeConnectView(), machine: machine));
        expect(find.text(nothing), findsNothing);
        expect(find.text(newAccount), findsNothing);
      }

      // Known to connect none: the line.
      const none = HomeConnectView(can: ReadyConnectableView(providers: []));
      await show(tester, cloud(none));
      expect(find.text(nothing), findsOneWidget);
      expect(find.text(newAccount), findsNothing);

      // Known to connect some: the steps.
      const some = HomeConnectView(
        can: ReadyConnectableView(providers: [atMicrosoft]),
      );
      await show(tester, cloud(some));
      expect(find.text(nothing), findsNothing);
      expect(connectAt(microsoft), findsOneWidget);

      // Unavailable: its why, and no steps.
      const unavailable = HomeConnectView(
        can: UnavailableConnectableView(
          why: "Only Cloud connects mail and calendar for now",
        ),
      );
      await show(tester, cloud(unavailable, machine: true));
      expect(
        find.text("Only Cloud connects mail and calendar for now."),
        findsOneWidget,
      );
      expect(find.text(nothing), findsNothing);
      expect(find.text(newAccount), findsNothing);
    });

    testWidgets("the home's flow, as the card shows it", (tester) async {
      final open = OpenConnectState(
        link: "https://sign-in.invalid/",
        expiresAt: signInExpiry,
      );
      await show(tester, cloud(flowIn(open)));
      expect(find.text("Finish signing in at Google."), findsOneWidget);
      expect(find.text(newAccount), findsNothing);

      await show(tester, cloud(flowIn(const ExpiredConnectState())));
      expect(
        find.text(
          "The sign-in at Google took too long. Choose Google "
          "again to start over.",
        ),
        findsOneWidget,
      );
      expect(connectAt(google), findsOneWidget);
    });

    testWidgets("takes away how the last flow ended as a step opens", (
      tester,
    ) async {
      const error = ErrorView(kind: ErrorKind.other, message: "Google is down");
      final sent = await show(
        tester,
        cloud(flowIn(const FailedConnectState(error: error))),
      );
      await open(tester, google);
      expect(find.text("Connect a Google account"), findsOneWidget);
      expect(sent, [const DismissConnectionIntent(home: "cloud")]);
    });
  });

  group("Settings' connections, on the fake", () {
    /// Shows the cloud home's connections as they change.
    Future<void> show(WidgetTester tester, ClientStore store) {
      tallView(tester);
      return tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: ValueListenableBuilder(
              valueListenable: store.homes,
              builder: (context, _, _) => ListView(
                children: [
                  HomeConnections(
                    home: cloudOf(store),
                    settings: store.settings.value,
                    store: store,
                  ),
                ],
              ),
            ),
          ),
        ),
      );
    }

    ConnectionView? connection(ClientStore store) =>
        cloudOf(store).connections.firstOrNull;

    testWidgets("connections_none: the steps, then the connection", (
      tester,
    ) async {
      final store = await startOn(tester, "connections_none");
      await show(tester, store);
      expect(connectAt(microsoft), findsOneWidget);
      await tester.tap(connectAt(google));
      await tester.pump();
      await tester.tap(find.text("Agree and continue"));
      await waitFor(tester, () => connection(store) != null);
      expect(find.text("user@example.com"), findsOneWidget);
      expect(find.text("Google · Mail and calendar"), findsOneWidget);
      expect(launcher.opened.length, 1);
    });

    testWidgets("connections_none: files at Dropbox", (tester) async {
      final store = await startOn(tester, "connections_none");
      await show(tester, store);
      await tester.tap(connectAt(dropbox));
      await tester.pump();
      await tester.tap(find.text("Agree and continue"));
      await waitFor(tester, () => connection(store) != null);
      expect(find.text("Dropbox · Files"), findsOneWidget);
    });

    testWidgets("mail_connected: Disconnect, then Disconnected", (
      tester,
    ) async {
      final store = await startOn(tester, "mail_connected");
      await show(tester, store);
      expect(find.text("Google · Mail"), findsOneWidget);
      await tester.tap(find.text("Disconnect"));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, "Disconnect"));
      await waitFor(
        tester,
        () => connection(store)?.state is DisconnectedConnectionState,
      );
      expect(find.text("Disconnected"), findsOneWidget);
    });

    testWidgets(
      "two Google accounts have their own Settings rows and disconnect separately",
      (tester) async {
        final store = await startOn(tester, "two_mail_accounts");
        const personal = "user@example.com";
        const work = "work@example.com";
        Finder accountRow(String address) => find.byWidgetPredicate(
          (widget) =>
              widget is Semantics &&
              widget.properties.button == true &&
              (widget.properties.label?.startsWith("$address, ") ?? false),
          description: "the Settings connection row for $address",
        );
        await openSettingsForTest(tester, store);
        await untilShown(tester, accountRow(work));
        expect(accountRow(work), findsOneWidget);
        expect(accountRow(personal), findsOneWidget);

        await openSettingsRow(tester, "Connect a service");
        await openSettingsRow(tester, "Cloud");
        await untilShown(tester, find.text("Connect a new account"));
        expect(connectAt(google), findsOneWidget);
        await press(tester, back);
        await press(tester, back);

        ConnectionState? state(String address) => cloudOf(store).connections
            .where((account) => account.address == address)
            .firstOrNull
            ?.state;
        for (final address in [work, personal]) {
          await untilShown(tester, accountRow(address));
          await press(tester, accountRow(address));
          await untilShown(tester, find.text("Disconnect"));
          await press(tester, find.text("Disconnect"));
          expect(find.text("Disconnect $address?"), findsOneWidget);
          await press(tester, find.widgetWithText(FilledButton, "Disconnect"));
          await waitFor(
            tester,
            () => state(address) is DisconnectedConnectionState,
          );
          expect(find.text("Disconnected"), findsOneWidget);
          if (address == work) {
            expect(state(personal), isA<ConnectedConnectionState>());
          }
          await press(tester, back);
        }
      },
    );

    testWidgets("connection_broken: why, then Disconnected", (tester) async {
      final store = await startOn(tester, "connection_broken");
      await show(tester, store);
      expect(find.text("user@example.com"), findsOneWidget);
      expect(find.text("Google · Mail and calendar"), findsOneWidget);
      expect(
        find.text(
          "Google no longer accepts lexe.bot's access to this account, so "
          "connect the account again.",
        ),
        findsOneWidget,
      );
      expect(find.text("Connect again"), findsOneWidget);
      await tester.tap(find.text("Disconnect"));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, "Disconnect"));
      await waitFor(
        tester,
        () => connection(store)?.state is DisconnectedConnectionState,
      );
      expect(find.text("Disconnected"), findsOneWidget);
    });

    testWidgets("connection_broken: Connect again, then connected", (
      tester,
    ) async {
      final store = await startOn(tester, "connection_broken");
      await show(tester, store);
      final id = connection(store)!.id;
      await tester.tap(find.text("Connect again"));
      await tester.pump();
      await tester.tap(find.text("Agree and continue"));
      await waitFor(
        tester,
        () => connection(store)?.state is ConnectedConnectionState,
      );
      expect(connection(store)!.id, id);
      expect(
        find.text(
          "Google no longer accepts lexe.bot's access to this account, so "
          "connect the account again.",
        ),
        findsNothing,
      );
      expect(find.text("Connect again"), findsNothing);
      expect(find.text("Disconnect"), findsOneWidget);
      expect(launcher.opened.length, 1);
    });

    testWidgets("connection_flow_open: the open flow", (tester) async {
      final store = await startOn(tester, "connection_flow_open");
      await show(tester, store);
      expect(find.text("Finish signing in at Google."), findsOneWidget);
      expect(launcher.opened.isEmpty, isTrue);
    });

    testWidgets("connections_unavailable: why, and no steps", (tester) async {
      final store = await startOn(tester, "connections_unavailable");
      await show(tester, store);
      expect(
        find.text("Cloud couldn't open your connected accounts."),
        findsOneWidget,
      );
      expect(find.text(newAccount), findsNothing);
    });

    testWidgets("connection_fails and connection_expires: how it ended", (
      tester,
    ) async {
      for (final (scenario, line) in [
        (
          "connection_fails",
          "You said no at Google, so nothing was connected.",
        ),
        (
          "connection_expires",
          "The sign-in at Google took too long. Choose "
              "Google again to start over.",
        ),
      ]) {
        final store = await startOn(tester, scenario);
        await show(tester, store);
        await tester.tap(connectAt(google));
        await tester.pump();
        await tester.tap(find.text("Agree and continue"));
        await waitFor(tester, () {
          final state = cloudOf(store).connect.flow?.state;
          return state is FailedConnectState || state is ExpiredConnectState;
        });
        expect(find.text(line), findsOneWidget);
        expect(connectAt(google), findsOneWidget);
      }
    });
  });

  group("the sign-in's link", () {
    // A fictional link, which no test prints: each check of it is a bool.
    const link = "https://accounts.invalid/o/oauth2/auth?state=fictional";

    HomesUpdate withFlow(ConnectState? state) => HomesUpdate(
      homes: [
        cloud(
          state == null
              ? const HomeConnectView(
                  can: ReadyConnectableView(providers: [atGoogle]),
                )
              : flowIn(state),
        ),
      ],
    );

    Future<TestStore> showFlow(WidgetTester tester, ConnectState? state) async {
      final t = TestStore()..signIn();
      t.apply(withFlow(state));
      final block = ValueNotifier(offerBlock());
      addTearDown(block.dispose);
      await pumpBlock(tester, t.store, block);
      return t;
    }

    OpenConnectState opened() =>
        OpenConnectState(link: link, expiresAt: signInExpiry);

    testWidgets("an offer loses its controls before the next frame", (
      tester,
    ) async {
      final copied = copies(tester);
      final t = TestStore()..signIn();
      t.apply(withFlow(opened()));
      t.openChat([offerBlock()]);
      await pumpBlock(tester, t.store, t.store.blocks["offer"]);
      for (final change in [
        BlocksUpdate(
          chat: "a",
          blocks: [offerBlock(call: "second")],
        ),
        const BlocksUpdate(chat: "a", keys: [], blocks: []),
      ]) {
        final buttons = [
          for (final (type, label) in [
            (FilledButton, "Open the sign-in"),
            (OutlinedButton, "Copy sign-in link"),
            (TextButton, "Cancel"),
          ])
            tester
                .widget<ButtonStyleButton>(find.widgetWithText(type, label))
                .onPressed!,
        ];
        t.apply(change);
        for (final press in buttons) {
          press();
        }
        await tester.pump();
        expect(t.dispatched, isEmpty);
        expect(launcher.opened.isEmpty, isTrue);
        expect(copied.isEmpty, isTrue);
      }
    });

    testWidgets("approval cannot cross grants or an account handoff", (
      tester,
    ) async {
      final t = TestStore()..signIn();
      for (final grant in [Grant.calendar, Grant.mail]) {
        t.apply(withFlow(null));
        t.store.dispatch(
          ConnectIntent(home: "cloud", provider: google, grants: [grant]),
        );
        if (grant == Grant.mail) t.apply(ready(other));
        t.apply(withFlow(opened()));
        await tester.pump();
        expect(launcher.opened.isEmpty, isTrue);
      }
    });

    testWidgets("old controls cannot cross accounts, unlock or recovery", (
      tester,
    ) async {
      final copied = copies(tester);
      final open = opened();
      final t = await showFlow(tester, open);
      final copy = find.widgetWithText(OutlinedButton, "Copy sign-in link");
      for (final updates in [
        [ready(other)],
        [locked(other), ready(other)],
        [
          const SessionUpdate(
            session: RecoveryCodeSessionView(account: other, code: "synthetic"),
          ),
          ready(other),
        ],
      ]) {
        final staleCopy = tester.widget<OutlinedButton>(copy).onPressed!;
        final staleOpen = tester
            .widget<FilledButton>(
              find.widgetWithText(FilledButton, "Open the sign-in"),
            )
            .onPressed!;
        for (final update in updates) {
          t.apply(update);
          staleCopy();
          staleOpen();
        }
        // Same home ID and even identical data, before the next frame.
        t.apply(withFlow(open));
        staleCopy();
        staleOpen();
        await tester.pump();
        expect(copied.isEmpty, isTrue);
        expect(launcher.opened.isEmpty, isTrue);
      }
      await tester.tap(copy);
      await tester.pump();
      expect(copied.length, 1);
      expect(find.text("Sign-in link copied."), findsOneWidget);
      expect(t.dispatched, isEmpty);
    });

    testWidgets("a late result belongs to one uninterrupted flow", (
      tester,
    ) async {
      final open = opened();
      final t = await showFlow(tester, open);
      final copy = find.text("Copy sign-in link");
      final writes = <Completer<void>>[];
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == "Clipboard.setData") {
            final write = Completer<void>();
            writes.add(write);
            await write.future;
          }
          return null;
        },
      );
      await tester.tap(copy);
      await tester.pump();
      t.apply(ready(other));
      t.apply(withFlow(open));
      await tester.pump();
      writes.single.complete();
      await tester.pump();
      expect(find.text("Sign-in link copied."), findsNothing);

      await tester.tap(copy);
      await tester.pump();
      t.apply(withFlow(const ConnectedConnectState()));
      t.apply(withFlow(open));
      await tester.pump();
      await tester.tap(copy);
      await tester.pump();
      expect(writes, hasLength(3));
      writes[1].completeError(PlatformException(code: "stale"));
      await tester.pump();
      expect(find.text("Couldn't copy the sign-in link."), findsNothing);
      t.apply(ready(other));
      t.apply(withFlow(open));
      await tester.pump();
      writes.last.complete();
      await tester.pump();
      expect(find.text("Sign-in link copied."), findsOneWidget);
    });

    testWidgets("Cancel during Starting suppresses a queued Open", (
      tester,
    ) async {
      final copied = copies(tester);
      final t = await showFlow(tester, null);
      await tester.tap(find.text("Continue with Google"));
      await tester.pump();
      await tester.tap(find.text("Agree and continue"));
      t.apply(withFlow(const StartingConnectState()));
      await tester.pump();
      await tester.tap(find.text("Cancel"));
      final open = opened();
      t.apply(withFlow(open));
      t.apply(withFlow(open));
      await tester.pump();
      expect(t.dispatched.last, const DismissConnectionIntent(home: "cloud"));
      expect(find.text("Open the sign-in"), findsNothing);
      expect(find.text("Copy sign-in link"), findsNothing);
      expect(find.text("Cancel"), findsNothing);
      expect(launcher.opened.isEmpty, isTrue);
      expect(copied.isEmpty, isTrue);
      t.apply(withFlow(null));
      await tester.pump();
      expect(find.text("Continue with Google"), findsOneWidget);
    });

    testWidgets("Copy waits for the clipboard and ignores obsolete buttons", (
      tester,
    ) async {
      final t = await showFlow(tester, opened());
      final copy = find.widgetWithText(OutlinedButton, "Copy sign-in link");
      final stale = tester.widget<OutlinedButton>(copy).onPressed!;
      final written = Completer<void>();
      var attempts = 0;
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method != "Clipboard.setData") return null;
          attempts++;
          await written.future;
          return null;
        },
      );

      await tester.tap(copy);
      await tester.pump();
      expect(attempts, 1);
      expect(find.text("Sign-in link copied."), findsNothing);

      // Even before Flutter replaces the button, it can't copy either link.
      final next = OpenConnectState(link: "$link-2", expiresAt: signInExpiry);
      t.apply(withFlow(next));
      stale();
      await tester.pump();
      written.complete();
      await tester.pump();
      expect(find.text("Sign-in link copied."), findsNothing);
      stale();
      final current = tester.widget<OutlinedButton>(copy).onPressed!;
      t.apply(withFlow(const ConnectedConnectState()));
      current();
      await tester.pump();
      expect(copy, findsNothing);
      current();
      expect(attempts, 1);
      expect(launcher.opened.isEmpty, isTrue);
      expect(t.dispatched, isEmpty);
    });

    testWidgets("Cancel, expiry and invalid links prevent copying", (
      tester,
    ) async {
      final copied = copies(tester);
      final t = await showFlow(tester, opened());
      final copy = find.widgetWithText(OutlinedButton, "Copy sign-in link");
      final stale = tester.widget<OutlinedButton>(copy).onPressed!;
      await tester.tap(find.text("Cancel"));
      stale();
      for (final state in [
        null,
        const OpenConnectState(link: link, expiresAt: 1),
        OpenConnectState(link: "", expiresAt: signInExpiry),
        const ExpiredConnectState(),
      ]) {
        t.apply(withFlow(state));
        await tester.pump();
        stale();
        expect(copy, findsNothing);
        expect(find.text("Open the sign-in"), findsNothing);
      }
      expect(copied.isEmpty, isTrue);
      expect(launcher.opened.isEmpty, isTrue);
      expect(t.dispatched, [const DismissConnectionIntent(home: "cloud")]);
    });

    testWidgets("opens once, stays private on copy failure, and retries", (
      tester,
    ) async {
      // What the app prints, and puts on the clipboard.
      final printed = <String>[];
      final debugPrintBefore = debugPrint;
      debugPrint = (message, {wrapWidth}) => printed.add(message ?? "");
      final platformCalls = <MethodCall>[];
      var attempts = 0;
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == "Clipboard.setData") {
            attempts++;
            if (attempts == 1) {
              throw PlatformException(code: "failed", message: link);
            }
            return null;
          }
          platformCalls.add(call);
          return null;
        },
      );
      final semantics = tester.ensureSemantics();

      final t = TestStore()..signIn();
      final open = opened();
      bool openedOnly(int times) =>
          launcher.opened.length == times &&
          launcher.opened.every((url) => url == link);

      await runZoned(
        zoneSpecification: ZoneSpecification(
          print: (_, _, _, line) => printed.add(line),
        ),
        () async {
          // A flow open before this device asked waits for the user.
          t.apply(withFlow(open));
          t.apply(withFlow(null));
          final block = ValueNotifier(offerBlock());
          addTearDown(block.dispose);
          await pumpBlock(tester, t.store, block);
          expect(launcher.opened.isEmpty, isTrue);

          // Asked here, it opens once, as it opens.
          await tester.tap(find.text("Continue with Google"));
          await tester.pump();
          await tester.tap(find.text("Agree and continue"));
          t.apply(withFlow(const StartingConnectState()));
          expect(launcher.opened.isEmpty, isTrue);
          t.apply(withFlow(open));
          t.apply(withFlow(open));
          await tester.pump();
          expect(openedOnly(1), isTrue);

          expect(attempts, 0);
          final copy = find.text("Copy sign-in link");
          await tester.tap(copy);
          await tester.pump();
          expect(find.text("Couldn't copy the sign-in link."), findsOneWidget);
          expect(find.text("Sign-in link copied."), findsNothing);
          await tester.tap(copy);
          await tester.pump();
          expect(attempts, 2);
          expect(find.text("Sign-in link copied."), findsOneWidget);
          expect(find.text("Couldn't copy the sign-in link."), findsNothing);
          expect(t.dispatched, hasLength(1));
          expect(openedOnly(1), isTrue);

          // The card's way back to it opens it again.
          await tester.tap(find.text("Open the sign-in"));
          await tester.pump();
          expect(openedOnly(2), isTrue);
        },
      );

      bool has(String? text) => text != null && text.contains(link);
      final shown = tester
          .widgetList<RichText>(find.byType(RichText))
          .any((text) => has(text.text.toPlainText()));
      expect(shown, isFalse);
      final tooltips = tester
          .widgetList<Tooltip>(find.byType(Tooltip))
          .any((tooltip) => has(tooltip.message));
      expect(tooltips, isFalse);
      final read = find.bySemanticsLabel(RegExp(RegExp.escape(link)));
      expect(read.evaluate().isEmpty, isTrue);
      semantics.dispose();
      debugPrint = debugPrintBefore;
      expect(printed.any(has), isFalse);
      expect(platformCalls.any((call) => has("${call.arguments}")), isFalse);
    });
  });
}
