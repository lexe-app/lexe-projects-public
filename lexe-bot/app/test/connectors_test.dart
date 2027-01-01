// Connectors, services' own tools connected to a home: each home's in
// Settings, with the step that adds one and how a refusal shows; the agent's
// offer of one as its card; a tool allowed always and Ask again; and the
// fake's scenarios of them.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AddressConnectTarget,
        AlwaysAllowIntent,
        ApprovalBlockContent,
        ApprovalMode,
        AskAgainIntent,
        AskedApprovalState,
        Block,
        CheckingDepositView,
        ConnectConnectorIntent,
        ConnectFlowView,
        ConnectState,
        ConnectedConnectorStateView,
        ConnectedOfferState,
        ConnectionProvider,
        ConnectorOfferBlockContent,
        ConnectorStateView,
        ConnectorToolGroupView,
        ConnectorToolKind,
        ConnectorToolView,
        ConnectorView,
        DismissConnectionIntent,
        ErrorKind,
        ErrorUpdate,
        ErrorView,
        FailedConnectState,
        HomeConnectView,
        HomeFilesView,
        HomeKind,
        HomeSecretsView,
        HomeView,
        HomesUpdate,
        Intent,
        ListedConnectTarget,
        ListedConnectorView,
        MemoryView,
        OpenChatIntent,
        OpenConnectState,
        PreviewSubject,
        PreviewView,
        ReadyConnectableView,
        RunView,
        SendMode,
        SendView,
        SettingsUpdate,
        SettingsView,
        SignInConnectorStateView,
        StartingConnectState,
        TextPreviewRow,
        ToolTitle,
        WaitingOfferState;
import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/connections.dart'
    show AddressStep, flowLine, stepTitle;
import 'package:lexe_bot/connectors.dart'
    show againStep, listedStep, offerStep, serviceDoes, tokenAt, updateLine;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, BlockView;
import 'package:lexe_bot/widget/connections.dart' show HomeConnections;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'block_list_test.dart' show pumpList;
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
    show
        back,
        openSettingsRow,
        press,
        settingsEntry,
        showSettings,
        waitForSettingsRoute;

const hey = ListedConnectorView(
  key: "hey",
  name: "HEY",
  host: "mcp.hey.com",
  runBy: "37signals",
  what: "mail, calendar and to-dos",
);
const ticktick = ListedConnectorView(
  key: "ticktick",
  name: "TickTick",
  host: "mcp.ticktick.com",
  runBy: "TickTick",
  what: "tasks",
  tokenAt: "In the web app: Settings > Account > API Token",
);

const heyAccess =
    "The agent can reach your mail, calendar and to-dos through HEY's own tools.";
const asksBeforeChanging = "It asks before a tool that changes anything.";
const asksBeforeSending =
    "It asks before using tools that may send to other people. "
    "Your Settings let it go ahead without asking for other changes. "
    "Some tools still ask every time.";

/// What the user is told of a pasted token where nobody says where to make
/// one.
const tokenHint =
    "Use this if the service gave you a token in place of a sign-in page.";

/// The client's refusal of an address with a sign-in in it.
const signedAddress =
    "Take the sign-in out of the address and use an API token";

/// HEY as a home keeps it, in `state`, with a tool that reads and one that
/// adds a to-do, allowed always if `allowed`, or asking every time if
/// `alwaysAsks`.
ConnectorView heyConnector({
  ConnectorStateView state = const ConnectedConnectorStateView(),
  bool allowed = false,
  bool alwaysAsks = false,
  ListedConnectorView? service = hey,
  List<ConnectorToolView> extraTools = const [],
  List<ConnectorToolGroupView>? toolGroups,
}) => ConnectorView(
  id: "c1",
  name: service?.name ?? "HEY",
  host: service?.host ?? "mcp.hey.com",
  listed: service?.key,
  service: service,
  state: state,
  tools: [
    const ConnectorToolView(
      name: "search_mail",
      title: "Search mail",
      kind: ConnectorToolKind.reads,
      asks: false,
      alwaysAllowed: false,
      alwaysAsks: false,
    ),
    ConnectorToolView(
      name: "add_todo",
      title: "Add a to-do",
      kind: ConnectorToolKind.writes,
      asks: alwaysAsks || !allowed,
      alwaysAllowed: allowed && !alwaysAsks,
      alwaysAsks: alwaysAsks,
    ),
    ...extraTools,
  ],
  toolGroups:
      toolGroups ??
      const [
        ConnectorToolGroupView(
          kind: ConnectorToolKind.reads,
          heading: "Reads (1)",
        ),
        ConnectorToolGroupView(
          kind: ConnectorToolKind.writes,
          heading: "Writes (1)",
        ),
      ],
  removing: false,
);

/// The fixtures' cloud home, or with `machine` its machine home, listing
/// `listed`, keeping `connectors`, with `flow`.
HomeView home({
  List<ListedConnectorView>? listed = const [hey, ticktick],
  List<ConnectorView> connectors = const [],
  ConnectFlowView? flow,
  bool machine = false,
}) {
  final shown = machine ? homes.last : homes.first;
  return HomeView(
    id: shown.id,
    kind: shown.kind,
    name: shown.name,
    selected: shown.selected,
    state: shown.state,
    connections: const [],
    connectors: connectors,
    connect: HomeConnectView(
      can: const ReadyConnectableView(providers: []),
      listed: listed,
      flow: flow,
    ),
    newChat: shown.newChat,
    files: const HomeFilesView(changesFiles: false, hasTrash: false),
    memory: const MemoryView(text: "", entries: [], len: 0, maxLen: 8000),
    secrets: const HomeSecretsView(kept: [], setsUses: false),
  );
}

ConnectFlowView tickTickFlow({
  required bool pasted,
  ConnectState state = const StartingConnectState(),
}) => ConnectFlowView(
  provider: ConnectionProvider.unknown,
  grants: const [],
  connector: ticktick.name,
  pasted: pasted,
  state: state,
);

/// Makes the view tall enough for Settings' step, which opens in place.
void tallView(WidgetTester tester, {double width = 800}) {
  tester.view.physicalSize = Size(width, 1600) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
}

/// Shows the home's connectors in Settings.
Future<TestStore> show(
  WidgetTester tester,
  HomeView home, {
  double width = 800,
}) async {
  tallView(tester, width: width);
  final t = TestStore()..signIn();
  t.apply(HomesUpdate(homes: [home]));
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: SingleChildScrollView(
          child: ListenableBuilder(
            listenable: Listenable.merge([t.store.homes, t.store.settings]),
            builder: (context, _) => HomeConnections(
              home: t.store.homes.value.single,
              settings: t.store.settings.value,
              store: t.store,
            ),
          ),
        ),
      ),
    ),
  );
  return t;
}

SettingsUpdate approvals(ApprovalMode mode, SendMode send) => SettingsUpdate(
  settings: SettingsView(
    modelFixed: false,
    mode: mode,
    send: SendView(
      mode: send,
      label: "",
      detail: "",
      mail: "",
      confirm: sendAsk.confirm,
    ),
    memory: true,
    about: aboutNothing,
    deposit: const CheckingDepositView(),
    earlierDeposits: const [],
    verification: unverified,
    version: "lexe.bot",
  ),
);

/// The button whose words are labelled `label` for a screen reader.
Finder labelled(String label) => find.byWidgetPredicate(
  (widget) => widget is Text && widget.semanticsLabel == label,
);

Future<void> tap(WidgetTester tester, String label) async {
  await tester.tap(find.text(label).last);
  await tester.pumpAndSettle();
}

/// The text in the field labelled `label`.
String fieldText(WidgetTester tester, String label) => tester
    .widget<TextField>(
      find.ancestor(of: find.text(label), matching: find.byType(TextField)),
    )
    .controller!
    .text;

/// What has focus: the label of the field, or the words of the button.
String? focused(WidgetTester tester) {
  final focus = FocusManager.instance.primaryFocus?.context;
  if (focus == null) return null;
  final field = focus.findAncestorWidgetOfExactType<TextField>();
  if (field != null) return field.decoration?.labelText;
  final button = focus.findAncestorWidgetOfExactType<TextButton>();
  return switch (button?.child) {
    final Text text => text.data,
    _ => null,
  };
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

/// The fake in `scenario`, started outside the test's fake clock, as the
/// store's loop runs there.
Future<ClientStore> fakeOn(WidgetTester tester, String scenario) async =>
    (await tester.runAsync(() async => startFake(scenario)))!;

/// Opens the fake's chat titled `title`, and gives the key of its last
/// block of type `T` once it is there.
Future<String> openChat<T>(
  WidgetTester tester,
  ClientStore store,
  String title,
) async {
  final key = await tester.runAsync(() async {
    await until(() => store.chats.value.any((chat) => chat.title == title));
    final chat = store.chats.value.firstWhere((chat) => chat.title == title);
    store.dispatch(OpenChatIntent(chat: chat.id));
    String? found() => store.blocks.keys
        .where((key) => store.blocks[key].value.content is T)
        .lastOrNull;
    await until(() => found() != null);
    return found()!;
  });
  return key!;
}

void main() {
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  group("a service's step", () {
    for (final (mode, send, approval) in [
      (ApprovalMode.ask, SendMode.ask, asksBeforeChanging),
      (ApprovalMode.ask, SendMode.auto, asksBeforeChanging),
      (ApprovalMode.auto, SendMode.ask, asksBeforeSending),
      (
        ApprovalMode.auto,
        SendMode.auto,
        "Your Settings let it go ahead without asking, including when it "
            "sends to other people. Some tools still ask every time.",
      ),
    ]) {
      test(
        "describes approvals with changes set to $mode and sending to $send",
        () {
          final settings = approvals(mode, send).settings;
          final added = heyConnector(service: null);
          final shown = home(connectors: [added]);
          expect(
            serviceDoes(listedStep(hey), shown, settings),
            "$heyAccess $approval",
          );
          const byAddress =
              "The agent can use the server's own tools. It asks before each use "
              "unless you've chosen Always allow for that tool.";
          expect(serviceDoes(null, shown, settings), byAddress);
          expect(serviceDoes(againStep(added), shown, settings), byAddress);
        },
      );
    }

    test("reads where its token is made from the home as it shows", () {
      final step = listedStep(ticktick);
      expect(tokenAt(step, home()), ticktick.tokenAt);
      expect(tokenAt(step, home(listed: const [hey])), isNull);
      expect(tokenAt(listedStep(hey), home()), isNull);

      // A connector added by its address may take one; one gone takes none.
      final added = heyConnector(service: null);
      expect(tokenAt(againStep(added), home(connectors: [added])), "");
      expect(tokenAt(againStep(added), home()), isNull);
      expect(tokenAt(const AddressStep(), null), "");
    });

    test("takes no token from the agent's offer", () {
      const offer = ConnectorOfferBlockContent(
        call: "call",
        home: "cloud",
        name: "TickTick",
        host: "mcp.ticktick.com",
        runBy: "TickTick",
        what: "tasks",
        target: ListedConnectTarget(key: "ticktick"),
        state: WaitingOfferState(),
      );
      expect(tokenAt(offerStep(offer), home()), isNull);
    });

    test("is headed by what it adds", () {
      expect(stepTitle(const AddressStep()), "Add a service by its address");
      expect(stepTitle(listedStep(hey)), "Connect HEY");
      expect(stepTitle(againStep(heyConnector())), "Sign in to HEY again");
    });

    test("starts a flow that says what it does", () {
      expect(flowLine(tickTickFlow(pasted: true)), "Connecting…");
      expect(flowLine(tickTickFlow(pasted: false)), "Opening the sign-in…");
    });
  });

  test("a home too old to list services asks for lexebot updated, on a "
      "person's own computer alone", () {
    expect(
      updateLine(home(listed: null, machine: true)),
      "Update lexebot on ${homes.last.name} to connect more services.",
    );
    expect(updateLine(home(machine: true)), isNull);
    expect(homes.first.kind, HomeKind.cloud);
    expect(updateLine(home(listed: null)), isNull);
  });

  group("Settings' connectors", () {
    const intent = ConnectConnectorIntent(
      home: "cloud",
      target: ListedConnectTarget(key: "ticktick"),
    );
    const link = "https://tasks.invalid/auth?state=one%2ftwo&next=a+b";
    ConnectFlowView opened({bool pasted = false, String url = link}) =>
        tickTickFlow(
          pasted: pasted,
          state: OpenConnectState(
            link: url,
            expiresAt: DateTime.now().millisecondsSinceEpoch ~/ 1000 + 600,
          ),
        );
    void update(TestStore t, ConnectFlowView? flow) =>
        t.apply(HomesUpdate(homes: [home(flow: flow)]));
    ConnectFlowView atHost(String host, ConnectState state) => ConnectFlowView(
      provider: ConnectionProvider.unknown,
      grants: const [],
      connector: host,
      pasted: false,
      state: state,
    );

    testWidgets("TickTick waits for approval and copies only on request", (
      tester,
    ) async {
      final copied = copies(tester);
      final t = await show(tester, home(), width: 300);

      await tester.tap(labelled("Connect TickTick"));
      await tester.pumpAndSettle();
      await tap(tester, "Use another browser");
      expect(t.dispatched, isEmpty);
      final agree = tester.widget<FilledButton>(
        find.widgetWithText(FilledButton, "Agree and continue"),
      );
      agree.onPressed!();
      agree.onPressed!();
      expect(t.dispatched, [intent]);

      final open = opened();
      update(t, tickTickFlow(pasted: false));
      update(t, open);
      update(t, open);
      await tester.pumpAndSettle();
      expect(launcher.opened.isEmpty, isTrue);
      expect(copied.isEmpty, isTrue);
      expect(find.text("Paste only into your own browser."), findsOneWidget);
      expect(
        tester.getTopLeft(find.text("Copy sign-in link")).dy,
        greaterThan(tester.getBottomLeft(find.text("Open the sign-in")).dy),
      );
      await tap(tester, "Copy sign-in link");
      expect(copied.length == 1 && copied.single == link, isTrue);
      expect(find.text("Sign-in link copied."), findsOneWidget);
      expect(launcher.opened.isEmpty, isTrue);
      expect(t.dispatched, hasLength(1));

      await tap(tester, "Cancel");
      update(t, null);
      await tester.pumpAndSettle();
      await tester.tap(labelled("Connect TickTick"));
      await tester.pumpAndSettle();
      expect(tester.widget<Checkbox>(find.byType(Checkbox)).value, isFalse);
      await tap(tester, "Agree and continue");
      update(t, open);
      await tester.pump();
      expect(launcher.opened.length, 1);
      expect(copied.length, 1);
    });

    testWidgets("unnamed addresses open once with the client's host spelling", (
      tester,
    ) async {
      const signIn = "https://tasks.invalid/sign-in";
      final copied = copies(tester);
      final t = TestStore()..signIn();
      for (final host in ["Tasks.Example.invalid", "[2001:db8::1]"]) {
        update(t, null);
        t.store.dispatch(
          ConnectConnectorIntent(
            home: "cloud",
            target: AddressConnectTarget(url: "https://$host:8443/mcp"),
          ),
        );
        update(t, atHost(host, const StartingConnectState()));
        final open = atHost(host, opened(url: signIn).state);
        update(t, open);
        update(t, open);
        await tester.pump();
        expect(
          launcher.opened.length == 1 && launcher.opened.single == signIn,
          isTrue,
        );
        launcher.opened.clear();
        expect(copied.isEmpty, isTrue);
      }
    });

    testWidgets("a background error before Starting leaves TickTick approved", (
      tester,
    ) async {
      final copied = copies(tester);
      final t = await show(tester, home());
      final notices = <ErrorView>[];
      final subscription = t.store.errors.listen(notices.add);
      addTearDown(subscription.cancel);
      await tester.tap(labelled("Connect TickTick"));
      await tester.pumpAndSettle();
      await tap(tester, "Agree and continue");

      const offline = ErrorView(kind: ErrorKind.network, message: "Offline");
      t.apply(const ErrorUpdate(error: offline));
      await tester.pump();
      expect(notices, [offline]);
      expect(find.text("Agree and continue"), findsNothing);
      expect(launcher.opened.isEmpty, isTrue);

      update(t, tickTickFlow(pasted: false));
      final open = opened();
      update(t, open);
      update(t, open);
      await tester.pump();
      expect(t.dispatched, [intent]);
      expect(launcher.opened.length, 1);
      expect(copied.isEmpty, isTrue);
    });

    testWidgets("an earlier address refusal cannot retire a later approval", (
      tester,
    ) async {
      const invalid = ConnectConnectorIntent(
        home: "cloud",
        target: AddressConnectTarget(url: "https://user@tasks.invalid/mcp"),
      );
      const refusal = ErrorUpdate(
        error: ErrorView(kind: ErrorKind.serverAddress, message: signedAddress),
      );
      final copied = copies(tester);
      for (final machine in [false, true]) {
        final t = TestStore()..signIn();
        void showBoth(ConnectFlowView? flow) => t.apply(
          HomesUpdate(
            homes: [
              home(flow: machine ? null : flow),
              home(machine: true, flow: machine ? flow : null),
            ],
          ),
        );
        showBoth(null);
        final refused = <ErrorView>[];
        final next = ConnectConnectorIntent(
          home: machine ? "laptop" : "cloud",
          target: intent.target,
        );
        t.store.dispatch(invalid);
        t.store.connect(next, refused.add);
        t.apply(refusal);
        expect(refused, isEmpty);
        showBoth(tickTickFlow(pasted: false));
        showBoth(opened());
        await tester.pump();
        expect(launcher.opened.length, 1);
        launcher.opened.clear();
        expect(copied.isEmpty, isTrue);

        // A later refusal still belongs to its own step.
        showBoth(null);
        t.store.dispatch(invalid);
        t.store.connect(next, refused.add);
        t.apply(refusal);
        expect(refused, isEmpty);
        const unavailable = ErrorView(
          kind: ErrorKind.other,
          message: "Unavailable",
        );
        t.apply(const ErrorUpdate(error: unavailable));
        expect(refused, [unavailable]);
        showBoth(opened());
        await tester.pump();
        expect(launcher.opened.isEmpty, isTrue);
      }
    });

    testWidgets("each home opens once as its own sign-in arrives", (
      tester,
    ) async {
      final t = TestStore()..signIn();
      final starting = tickTickFlow(pasted: false);
      const first = "https://tasks.invalid/first";
      const second = "https://tasks.invalid/second";
      final a = opened(url: first);
      final b = opened(url: second);
      void updateBoth(ConnectFlowView? a, ConnectFlowView? b) => t.apply(
        HomesUpdate(
          homes: [
            home(flow: a),
            home(machine: true, flow: b),
          ],
        ),
      );

      updateBoth(null, null);
      t.store.dispatch(intent);
      t.store.dispatch(
        const ConnectConnectorIntent(
          home: "laptop",
          target: ListedConnectTarget(key: "ticktick"),
        ),
      );
      updateBoth(starting, null);
      updateBoth(a, null);
      await tester.pump();
      expect(launcher.opened.length, 1);
      updateBoth(a, starting);
      updateBoth(null, starting);
      updateBoth(null, b);
      updateBoth(null, b);
      await tester.pump();
      expect(launcher.opened.length, 2);
      expect(
        launcher.opened.first == first && launcher.opened.last == second,
        isTrue,
      );
    });

    testWidgets("a replaced or removed attempt cannot launch another flow", (
      tester,
    ) async {
      final t = TestStore()..signIn();
      final open = opened();
      update(t, null);
      t.store.dispatch(intent);
      update(t, tickTickFlow(pasted: false));
      update(
        t,
        ConnectFlowView(
          provider: ConnectionProvider.unknown,
          grants: const [],
          connector: hey.name,
          pasted: false,
          state: open.state,
        ),
      );
      update(t, open);
      update(t, null);
      t.store.dispatch(intent);
      update(t, tickTickFlow(pasted: false));
      update(t, null);
      update(t, open);
      update(t, null);
      t.store.dispatch(intent);
      t.apply(const HomesUpdate(homes: []));
      update(t, open);
      await tester.pump();
      expect(launcher.opened.isEmpty, isTrue);
    });

    testWidgets("a token or a refusal clears any pending automatic open", (
      tester,
    ) async {
      final copied = copies(tester);
      final t = await show(tester, home());
      final store = t.store;

      store.dispatch(intent);
      store.dispatch(
        ConnectConnectorIntent(
          home: "cloud",
          target: intent.target,
          token: "synthetic-token-only",
        ),
      );
      update(t, opened());
      update(t, opened(pasted: true));
      await tester.pump();
      expect(find.text("Copy sign-in link"), findsNothing);
      expect(find.text("Open the sign-in"), findsNothing);

      final refused = <ErrorView>[];
      store.connect(intent, refused.add);
      t.apply(
        const ErrorUpdate(
          error: ErrorView(kind: ErrorKind.other, message: "Unavailable"),
        ),
      );
      update(t, opened());
      await tester.pump();
      expect(refused, hasLength(1));
      expect(launcher.opened.isEmpty, isTrue);
      expect(copied.isEmpty, isTrue);
    });

    testWidgets("a connector: its tools, Ask again for one allowed always, "
        "and its buttons named", (tester) async {
      final why = SignInConnectorStateView(why: "HEY refused its sign-in");
      final t = await show(
        tester,
        home(connectors: [heyConnector(state: why, allowed: true)]),
      );
      expect(find.text("HEY refused its sign-in."), findsOneWidget);
      expect(labelled("Sign in to HEY again"), findsOneWidget);
      expect(labelled("Disconnect HEY"), findsOneWidget);

      await tap(tester, "Writes (1)");
      expect(find.text("Always allowed"), findsOneWidget);
      expect(find.text("Asks first"), findsNothing);
      expect(labelled("Ask again before Add a to-do"), findsOneWidget);
      await tap(tester, "Ask again");
      expect(t.dispatched, [
        const AskAgainIntent(home: "cloud", connector: "c1", tool: "add_todo"),
      ]);
    });

    final toolLayouts = ValueVariant({(390.0, 1.0), (320.0, 3.12)});
    testWidgets("tool names start at their group headings", (tester) async {
      final (width, scale) = toolLayouts.currentValue!;
      final connector = heyConnector(
        toolGroups: const [
          ConnectorToolGroupView(
            kind: ConnectorToolKind.reads,
            heading: "Reads (2)",
          ),
          ConnectorToolGroupView(
            kind: ConnectorToolKind.writes,
            heading: "Writes (1)",
          ),
          ConnectorToolGroupView(
            kind: ConnectorToolKind.sends,
            heading: "Sends (1)",
          ),
          ConnectorToolGroupView(
            kind: ConnectorToolKind.other,
            heading: "Other (1)",
          ),
        ],
        extraTools: const [
          ConnectorToolView(
            name: "send_draft",
            title: "Send a draft",
            kind: ConnectorToolKind.sends,
            asks: true,
            alwaysAllowed: false,
            alwaysAsks: true,
          ),
          ConnectorToolView(
            name: "list_contacts",
            title: "List contacts",
            kind: ConnectorToolKind.reads,
            asks: false,
            alwaysAllowed: false,
            alwaysAsks: false,
          ),
          ConnectorToolView(
            name: "other_tool",
            kind: ConnectorToolKind.other,
            asks: true,
            alwaysAllowed: false,
            alwaysAsks: false,
          ),
        ],
      );
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await show(tester, home(connectors: [connector]), width: width);
      expect(find.text("mcp.hey.com · 5 tools"), findsOneWidget);
      const groups = {
        "Reads (2)": ["Search mail", "List contacts"],
        "Writes (1)": ["Add a to-do"],
        "Sends (1)": ["Send a draft"],
        "Other (1)": ["other_tool"],
      };
      final tiles = find.byType(ExpansionTile);
      expect(
        tester
            .widgetList<ExpansionTile>(tiles)
            .map((tile) => (tile.title as Text).data),
        groups.keys,
      );
      for (final heading in groups.keys) {
        expect(
          find.bySemanticsLabel(RegExp(RegExp.escape(heading))),
          findsOneWidget,
        );
        final control = find.ancestor(
          of: find.text(heading),
          matching: find.byType(ListTile),
        );
        final rect = tester.getRect(control);
        expect(rect.height, greaterThanOrEqualTo(44));
        expect(rect.right, lessThanOrEqualTo(width));
      }
      for (final name in groups.values.expand((names) => names)) {
        expect(find.text(name), findsNothing);
      }

      for (final MapEntry(key: heading, value: names) in groups.entries) {
        final title = find.text(heading);
        await tester.ensureVisible(title);
        await tap(tester, heading);
        final left = tester.getTopLeft(title).dx;
        for (final name in names) {
          expect(tester.getTopLeft(find.text(name)).dx, left);
        }
      }
      expect(
        tester.getTopLeft(find.text("Search mail")).dy,
        lessThan(tester.getTopLeft(find.text("List contacts")).dy),
      );
      expect(tester.takeException(), isNull);
    }, variant: toolLayouts);

    testWidgets("one known kind still has a closed group", (tester) async {
      const tasks = ConnectorView(
        id: "c2",
        name: "Tasks",
        host: "tasks.example",
        state: ConnectedConnectorStateView(),
        tools: [
          ConnectorToolView(
            name: "list_tasks",
            title: "List tasks",
            kind: ConnectorToolKind.reads,
            asks: false,
            alwaysAllowed: false,
            alwaysAsks: false,
          ),
        ],
        toolGroups: [
          ConnectorToolGroupView(
            kind: ConnectorToolKind.reads,
            heading: "Reads (1)",
          ),
        ],
        removing: false,
      );
      await show(tester, home(connectors: [tasks]));
      expect(find.byType(ExpansionTile), findsOneWidget);
      expect(find.text("List tasks"), findsNothing);
      await tap(tester, "Reads (1)");
      expect(find.text("List tasks"), findsOneWidget);
    });

    testWidgets("tools of unknown kinds share a closed Its tools list", (
      tester,
    ) async {
      const tasks = ConnectorView(
        id: "c2",
        name: "Tasks",
        host: "tasks.example",
        state: ConnectedConnectorStateView(),
        tools: [
          ConnectorToolView(
            name: "list_tasks",
            title: "List tasks",
            kind: ConnectorToolKind.other,
            asks: true,
            alwaysAllowed: false,
            alwaysAsks: false,
          ),
          ConnectorToolView(
            name: "add_task",
            title: "Add a task",
            kind: ConnectorToolKind.other,
            asks: true,
            alwaysAllowed: false,
            alwaysAsks: false,
          ),
        ],
        toolGroups: [
          ConnectorToolGroupView(
            kind: ConnectorToolKind.other,
            heading: "Its tools",
          ),
        ],
        removing: false,
      );
      await show(tester, home(connectors: [tasks]));
      expect(find.byType(ExpansionTile), findsOneWidget);
      expect(find.text("List tasks"), findsNothing);
      await tap(tester, "Its tools");
      expect(find.text("List tasks"), findsOneWidget);
      expect(find.text("Add a task"), findsOneWidget);
      expect(find.text("Asks first"), findsNWidgets(2));
    });

    testWidgets("the open tool list follows chat and send approvals", (
      tester,
    ) async {
      final connector = heyConnector(
        alwaysAsks: true,
        extraTools: const [
          ConnectorToolView(
            name: "another_tool",
            kind: ConnectorToolKind.writes,
            asks: true,
            alwaysAllowed: false,
            alwaysAsks: true,
          ),
        ],
        toolGroups: const [
          ConnectorToolGroupView(
            kind: ConnectorToolKind.reads,
            heading: "Reads (1)",
          ),
          ConnectorToolGroupView(
            kind: ConnectorToolKind.writes,
            heading: "Writes (2)",
          ),
        ],
      );
      final t = await show(tester, home(connectors: [connector]), width: 320);
      await tap(tester, "Writes (2)");
      final unavailable = find.text("‘Always allow’ unavailable");
      final alwaysAsks = find.text("Always asks first");
      final routines = find.text(
        "For new chat requests, the agent asks before sending. Routines set "
        "to go ahead without asking can still send with eligible tools.",
      );
      final auto = find.text(
        "For new chat requests and routine runs, the agent can send "
        "without asking if the tool supports it.",
      );
      expect(unavailable, findsNWidgets(2));
      expect(alwaysAsks, findsNothing);
      expect(routines, findsNothing);
      expect(auto, findsNothing);

      t.apply(approvals(ApprovalMode.ask, SendMode.auto));
      await tester.pump();
      expect(unavailable, findsNWidgets(2));
      expect(alwaysAsks, findsNothing);
      expect(routines, findsOneWidget);
      expect(auto, findsNothing);

      t.apply(approvals(ApprovalMode.auto, SendMode.auto));
      await tester.pump();
      expect(unavailable, findsNWidgets(2));
      expect(alwaysAsks, findsNothing);
      expect(routines, findsNothing);
      expect(auto, findsOneWidget);

      t.apply(
        HomesUpdate(
          homes: [
            home(connectors: [heyConnector(alwaysAsks: true)]),
          ],
        ),
      );
      await tester.pump();
      expect(unavailable, findsOneWidget);
      expect(auto, findsOneWidget);

      t.apply(approvals(ApprovalMode.auto, SendMode.ask));
      await tester.pump();
      expect(alwaysAsks, findsOneWidget);
      expect(unavailable, findsNothing);
      expect(routines, findsNothing);
      expect(auto, findsNothing);
      expect(find.text("Always allowed"), findsNothing);
      expect(find.text("Asks first"), findsNothing);
      expect(find.text("Ask again"), findsNothing);
      expect(t.dispatched, isEmpty);
    });

    testWidgets("an address at a listed host keeps its always-asks label", (
      tester,
    ) async {
      final connector = heyConnector(alwaysAsks: true, service: null);
      final t = await show(tester, home(connectors: [connector]));
      t.apply(approvals(ApprovalMode.auto, SendMode.auto));
      await tester.pump();
      await tap(tester, "Writes (1)");
      expect(find.text("Always asks first"), findsOneWidget);
      expect(find.text("‘Always allow’ unavailable"), findsNothing);
      expect(
        find.textContaining("the agent can send without asking"),
        findsNothing,
      );
      expect(find.text("Ask again"), findsNothing);
    });

    testWidgets("Another service: its step, its hints, and focus on the "
        "token's field and back", (tester) async {
      await show(tester, home());
      expect(find.text("Another service"), findsOneWidget);
      expect(find.text("Paste the address of its MCP server"), findsOneWidget);
      await tester.tap(labelled("Add a service by its address"));
      await tester.pumpAndSettle();

      expect(find.text("Add a service by its address"), findsOneWidget);
      expect(
        find.text(
          "Only add a server you trust. Your agent reads whatever it sends "
          "back and may act on it. Don't put a password or key in the "
          "address: use an API token.",
        ),
        findsOneWidget,
      );
      expect(
        find.text("Leave empty to name it after its address."),
        findsOneWidget,
      );

      await tap(tester, "Use another browser");
      await tap(tester, "Use an API token instead");
      expect(find.text("Use another browser"), findsNothing);
      expect(find.text(tokenHint), findsOneWidget);
      expect(focused(tester), "API token");
      await tap(tester, "Sign in instead");
      expect(focused(tester), "Use an API token instead");
      expect(tester.widget<Checkbox>(find.byType(Checkbox)).value, isFalse);
    });

    testWidgets(
      "clearing the address before Agree allows Cancel or correction",
      (tester) async {
        final t = await show(tester, home());
        final button = find.widgetWithText(FilledButton, "Agree and continue");
        Future<TextEditingController> clearBeforeAgree() async {
          await tester.tap(labelled("Add a service by its address"));
          await tester.pumpAndSettle();
          final address = tester
              .widget<TextField>(find.byType(TextField).first)
              .controller!;
          address.text = "https://tasks.invalid/mcp";
          await tester.pump();
          final agree = tester.widget<FilledButton>(button).onPressed!;
          address.clear();
          agree();
          await tester.pump();
          expect(t.dispatched, isEmpty);
          expect(tester.widget<FilledButton>(button).onPressed, isNull);
          return address;
        }

        await clearBeforeAgree();
        await tap(tester, "Cancel");
        expect(button, findsNothing);

        final address = await clearBeforeAgree();
        address.text = "https://fixed.invalid/mcp";
        await tester.pump();
        await tap(tester, "Agree and continue");
        expect(t.dispatched, [
          const ConnectConnectorIntent(
            home: "cloud",
            target: AddressConnectTarget(url: "https://fixed.invalid/mcp"),
          ),
        ]);
      },
    );

    testWidgets("connects on Enter in a field", (tester) async {
      const host = "tasks.invalid";
      const address = "https://$host/mcp";
      final copied = copies(tester);
      final t = await show(tester, home());
      await tester.tap(labelled("Add a service by its address"));
      await tester.pumpAndSettle();
      await tap(tester, "Use another browser");
      await tester.enterText(find.byType(TextField).first, address);
      await tester.testTextInput.receiveAction(TextInputAction.go);
      await tester.pumpAndSettle();
      expect(t.dispatched, [
        const ConnectConnectorIntent(
          home: "cloud",
          target: AddressConnectTarget(url: address),
        ),
      ]);
      update(t, atHost(host, const StartingConnectState()));
      await tester.pump();
      update(t, atHost(host, opened().state));
      await tester.pumpAndSettle();
      expect(launcher.opened.isEmpty, isTrue);
      expect(copied.isEmpty, isTrue);
      await tap(tester, "Copy sign-in link");
      expect(copied.length == 1 && copied.single == link, isTrue);
      expect(launcher.opened.isEmpty, isTrue);
      expect(t.dispatched, hasLength(1));
    });

    testWidgets("a refused connect opens its step again, saying why, with "
        "what was typed", (tester) async {
      const url = "https://me:secret@mcp.example.com/mcp";
      final t = await show(tester, home());
      t.onDispatch = (_) => t.apply(
        const ErrorUpdate(
          error: ErrorView(
            kind: ErrorKind.serverAddress,
            message: signedAddress,
          ),
        ),
      );
      await tester.tap(labelled("Add a service by its address"));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField).first, url);
      await tester.enterText(find.byType(TextField).at(1), "Docs");
      await tap(tester, "Use another browser");
      await tap(tester, "Agree and continue");
      expect(tester.widget<Checkbox>(find.byType(Checkbox)).value, isFalse);

      expect(find.text("$signedAddress."), findsOneWidget);
      expect(find.text("Add a service by its address"), findsOneWidget);
      expect(fieldText(tester, "Address"), url);
      expect(fieldText(tester, "Name"), "Docs");
    });

    testWidgets("Sign in again reads where its token is made as it shows", (
      tester,
    ) async {
      final why = SignInConnectorStateView(why: "TickTick refused the token");
      ConnectorView connector(ListedConnectorView service) =>
          heyConnector(state: why, service: service);
      final none = ListedConnectorView(
        key: ticktick.key,
        name: ticktick.name,
        host: ticktick.host,
        runBy: ticktick.runBy,
        what: ticktick.what,
      );
      await show(tester, home(connectors: [connector(none)]));
      await tap(tester, "Sign in again");
      expect(find.text("Use an API token instead"), findsNothing);

      await show(tester, home(connectors: [connector(ticktick)]));
      await tap(tester, "Use an API token instead");
      expect(find.text(ticktick.tokenAt!), findsOneWidget);
    });

    testWidgets("a starting flow: Cancel, and Connecting… for a pasted "
        "token's", (tester) async {
      final t = await show(tester, home(flow: tickTickFlow(pasted: true)));
      expect(find.text("Connecting…"), findsOneWidget);
      expect(find.text("Copy sign-in link"), findsNothing);
      // The flow's spinner never settles.
      await tester.tap(find.text("Cancel"));
      await tester.pump();
      expect(t.dispatched, [const DismissConnectionIntent(home: "cloud")]);

      await show(tester, home(flow: tickTickFlow(pasted: false)));
      expect(find.text("Opening the sign-in…"), findsOneWidget);
      expect(find.text("Cancel"), findsOneWidget);
    });

    testWidgets("asks for lexebot updated on a person's own computer", (
      tester,
    ) async {
      await show(tester, home(listed: null, machine: true));
      expect(
        find.text(
          "Update lexebot on ${homes.last.name} to connect more services.",
        ),
        findsOneWidget,
      );
      await show(tester, home(listed: null));
      expect(find.textContaining("Update lexebot"), findsNothing);
    });
  });

  group("an approval of a connector's tool", () {
    /// What a call of HEY's tool will do, as the core lays it out.
    const PreviewView creates = PreviewView(
      subject: PreviewSubject.other,
      name: "HEY",
      detail: "Create a to-do",
      rows: [TextPreviewRow(text: "title: Milk")],
      notes: [],
    );

    /// Shows an asked approval, which the client lets be allowed always if
    /// `always`, saying what the call will do as `preview` lays it out, all
    /// of its input if `showsInput`.
    Future<List<Intent>> showApproval(
      WidgetTester tester, {
      required bool always,
      required bool alwaysAsks,
      PreviewView? preview,
      bool showsInput = true,
    }) async {
      final t = await pumpList(
        tester,
        blocks: [
          Block(
            key: "p",
            at: 1,
            content: ApprovalBlockContent(
              call: "n-c",
              name: "call_connector_tool",
              title: const ToolTitle(action: "HEY · Create a to-do"),
              input: '{"connector": "HEY", "tool": "create_todo"}',
              preview: preview,
              callsConnector: true,
              showsInput: showsInput,
              state: const AskedApprovalState(signed: false),
              always: always,
              alwaysAsks: alwaysAsks,
            ),
          ),
        ],
        run: RunView.waitingApproval,
      );
      return t.dispatched;
    }

    /// The raw input's panel.
    Finder input() => find.textContaining('"tool": "create_todo"');

    testWidgets("names its connector and tool, its input under Details", (
      tester,
    ) async {
      await showApproval(
        tester,
        always: true,
        alwaysAsks: false,
        preview: creates,
      );
      final title = "Allow: HEY · Create a to-do";
      expect(find.text(title, findRichText: true), findsOne);
      expect(find.text("title: Milk"), findsOne);
      expect(find.text("HEY"), findsNothing);
      expect(input(), findsNothing);
      await tap(tester, "Details");
      expect(input(), findsOne);
    });

    testWidgets("shows its input at first without Always allow", (
      tester,
    ) async {
      await showApproval(
        tester,
        always: false,
        alwaysAsks: true,
        preview: creates,
      );
      expect(input(), findsOne);
    });

    testWidgets("shows its input at first where its lines show part", (
      tester,
    ) async {
      await showApproval(
        tester,
        always: true,
        alwaysAsks: false,
        preview: creates,
        showsInput: false,
      );
      expect(input(), findsOne);
      expect(find.text("Always allow"), findsOne);
    });

    testWidgets("may be allowed always where the client offers it", (
      tester,
    ) async {
      final sent = await showApproval(tester, always: true, alwaysAsks: false);
      await tap(tester, "Always allow");
      expect(sent, [const AlwaysAllowIntent(chat: "a", call: "n-c")]);
    });

    testWidgets("is allowed once alone where the tool asks every time", (
      tester,
    ) async {
      await showApproval(tester, always: false, alwaysAsks: true);
      expect(find.text("Always allow"), findsNothing);
      expect(find.text("Allow"), findsOneWidget);
    });
  });

  group("connectors, on the fake", () {
    testWidgets("connector_offer_waiting: the card, connected", (tester) async {
      final store = await fakeOn(tester, "connector_offer_waiting");
      final key = await openChat<ConnectorOfferBlockContent>(
        tester,
        store,
        "Hatch's reply",
      );
      final block = store.blocks[key];
      await waitFor(tester, () => store.settings.value != null);
      expect(store.settings.value?.mode, ApprovalMode.auto);
      expect(store.settings.value?.send.mode, SendMode.ask);
      await pumpBlock(tester, store, block);
      expect(find.text("Connect HEY"), findsOneWidget);
      expect(
        find.text("To look for Hatch's reply in your HEY mail"),
        findsOneWidget,
      );
      final does = find.text("$heyAccess $asksBeforeSending");
      expect(does, findsOneWidget);

      await tap(tester, "Continue");
      expect(find.text("mcp.hey.com, run by 37signals"), findsOneWidget);
      expect(does, findsOneWidget);
      expect(find.textContaining(asksBeforeChanging), findsNothing);
      expect(find.text("Use an API token instead"), findsNothing);
      await tester.tap(find.text("Agree and continue"));
      await waitFor(
        tester,
        () => switch (block.value.content) {
          ConnectorOfferBlockContent(:final state) =>
            state is ConnectedOfferState,
          _ => false,
        },
      );
      expect(find.text("Connected HEY"), findsOneWidget);
      expect(launcher.opened.length, 1);
    });

    for (final size in [const Size(320, 900), const Size(390, 844)]) {
      final width = size.width.toInt();
      testWidgets("names another account at $width pt with largest text", (
        tester,
      ) async {
        final store = await fakeOn(tester, "connectors_connected");
        HomeView cloud() =>
            store.homes.value.firstWhere((home) => home.kind == HomeKind.cloud);
        await showSettings(tester, store, size: size, scale: 3.118);
        await tester.tap(settingsEntry);
        await tester.pump();
        await waitForSettingsRoute(tester);
        await openSettingsRow(tester, "HEY");
        await untilShown(tester, find.text("Add another account"));
        await press(tester, find.text("Add another account"));
        final label = find.text("Account name");
        final input = find.byType(TextField);
        await untilShown(tester, input);
        await tester.ensureVisible(input);
        await tester.pump();
        expect(tester.getSemantics(input).label, "Account name");
        expect(tester.takeException(), isNull);
        Future<void> submit(String name) async {
          await tester.ensureVisible(input);
          await tester.enterText(input, name);
          await tester.pump();
          final agree = find.text("Agree and continue");
          await tester.ensureVisible(agree);
          await tester.tap(agree);
        }

        await submit("hey");
        final error = find.text(
          "Another connector is named hey. Choose a different name.",
        );
        await untilShown(tester, error);
        await tester.pumpAndSettle();
        expect(error, findsOneWidget);
        expect(tester.widget<TextField>(input).controller?.text, "hey");
        final labelText = tester.renderObject<RenderParagraph>(label);
        expect(labelText.didExceedMaxLines, isFalse);
        expect(
          tester.getBottomLeft(label).dy,
          lessThan(tester.getTopLeft(input).dy),
        );
        final gap =
            tester.getTopLeft(error).dy - tester.getBottomLeft(input).dy;
        expect(gap, inInclusiveRange(0, 8));
        expect(error.hitTestable(), findsOneWidget);
        final errorData = tester.getSemantics(error).getSemanticsData();
        expect(errorData.flagsCollection.isLiveRegion, isTrue);

        await submit("HEY   work");
        await waitFor(
          tester,
          () => cloud().connectors.any(
            (account) =>
                account.name == "HEY work" &&
                account.state is ConnectedConnectorStateView,
          ),
        );
        expect(launcher.opened, hasLength(1));
        await press(tester, back);
        await untilShown(tester, find.text("HEY work"));
        expect(find.text("HEY"), findsOneWidget);
        await openSettingsRow(tester, "HEY work");
        await untilShown(tester, find.text("Add another account"));
        expect(find.text("Sign in again"), findsNothing);
        expect(find.text("Disconnect"), findsOneWidget);
        expect(tester.takeException(), isNull);
      });
    }

    testWidgets("another account offer names the work account before sign-in", (
      tester,
    ) async {
      final store = await fakeOn(tester, "connector_another_waiting");
      final key = await openChat<ConnectorOfferBlockContent>(
        tester,
        store,
        "Work mail at HEY",
      );
      final block = store.blocks[key];
      await pumpBlock(tester, store, block);
      expect(find.text("Connect HEY work"), findsOneWidget);
      final namesHey = find.textContaining("through HEY's own tools");
      expect(namesHey, findsOneWidget);
      await tap(tester, "Continue");
      expect(find.text("Account name"), findsNothing);
      expect(namesHey, findsOneWidget);
      await tester.tap(find.text("Agree and continue"));
      await waitFor(
        tester,
        () => switch (block.value.content) {
          ConnectorOfferBlockContent(:final state) =>
            state is ConnectedOfferState,
          _ => false,
        },
      );
      expect(find.text("Connected HEY work"), findsOneWidget);
      final names = store.homes.value
          .expand((home) => home.connectors)
          .map((account) => account.name);
      expect(names, ["HEY", "HEY work"]);
    });

    testWidgets("connector_call_waiting: a send asks every time", (
      tester,
    ) async {
      final store = await fakeOn(tester, "connector_call_waiting");
      final key = await openChat<ApprovalBlockContent>(
        tester,
        store,
        "Thanking Hatch",
      );
      await pumpBlock(tester, store, store.blocks[key]);
      expect(find.text("Allow"), findsOneWidget);
      expect(find.text("Always allow"), findsNothing);
    });

    testWidgets("connectors_connected: a server that doesn't resolve fails", (
      tester,
    ) async {
      final store = await fakeOn(tester, "connectors_connected");
      HomeView cloud() =>
          store.homes.value.firstWhere((home) => home.kind == HomeKind.cloud);
      await tester.runAsync(
        () => until(
          () => store.homes.value.any(
            (home) => home.kind == HomeKind.cloud && home.connectors.isNotEmpty,
          ),
        ),
      );
      tallView(tester);
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: ValueListenableBuilder(
              valueListenable: store.homes,
              builder: (context, _, _) => ListView(
                children: [
                  HomeConnections(
                    home: cloud(),
                    settings: store.settings.value,
                    store: store,
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      await tester.tap(labelled("Add a service by its address"));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byType(TextField).first,
        "https://tasks.invalid/mcp",
      );
      // Draws Agree enabled by the typed address.
      await tester.pump();
      await tester.tap(find.text("Agree and continue"));
      await waitFor(
        tester,
        () => cloud().connect.flow?.state is FailedConnectState,
      );
      expect(
        find.text(
          "Couldn't connect tasks.invalid. Couldn't reach the server: no "
          "such host.",
        ),
        findsOneWidget,
      );
    });
  });
}
