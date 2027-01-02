// Views to feed a store in tests, with no client.

import 'dart:convert' show utf8;
import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart' show ChatExport;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AboutView,
        AccountView,
        ActivePlanStanding,
        AllowanceView,
        AppleOutcome,
        AsleepHomeState,
        AssistantBlockContent,
        AttachmentView,
        Block,
        BlocksUpdate,
        CanView,
        ChatSummary,
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        ComputerView,
        ConfirmView,
        CostView,
        CreditsAction,
        CreditsSummary,
        CreditsUpdate,
        CreditsView,
        DeletionView,
        DiskView,
        EnclaveCheckView,
        EndsCreditsPlan,
        ErrorView,
        ExportParts,
        FileCache,
        FileSaveState,
        FileView,
        HaltView,
        HomeConnectView,
        HomeFilesView,
        HomeKind,
        HomeSecretsView,
        HomeState,
        HomeView,
        HomesUpdate,
        HostCheckView,
        Intent,
        LiveSyncState,
        MemoryView,
        MethodsView,
        NeedsCodePairingState,
        NormalCreditsStanding,
        OfferView,
        OnlineHomeState,
        ParagraphMdBlock,
        PlainNewChatView,
        PlanView,
        PrivacyLevelView,
        ReadySessionView,
        RunView,
        SendMode,
        SendView,
        SessionUpdate,
        SignupPolicy,
        SyncState,
        SyncView,
        TextFileState,
        TextInline,
        UnpairedHomeState,
        Update,
        UsdCreditsPlanPrice,
        UserBlockContent,
        VerificationView,
        ViewingIntent;
import 'package:flutter/services.dart' show PlatformException, SystemChannels;
import 'package:flutter_test/flutter_test.dart' show WidgetTester;
import 'package:lexe_bot/desktop_view.dart' show OpenDesktopView;
import 'package:lexe_bot/live_view.dart' show OpenLiveView;
import 'package:lexe_bot/store.dart'
    show
        AppleTransactions,
        Attach,
        AttachIncognito,
        ClientStore,
        FakeServer,
        ReportReply,
        SendFeedback,
        Server;
import 'package:lexe_bot/transfers.dart' show FileCalls, PlatformSaver, Saver;
import 'package:lexe_bot/updater.dart' show CarriedDrafts;
import 'package:lexe_bot/widget/attached.dart' show checkedPicture;
import 'package:url_launcher_platform_interface/link.dart' show LinkDelegate;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show LaunchOptions, UrlLauncherPlatform;

/// A store over updates the test sends, which records what it dispatches.
class TestStore {
  TestStore({
    Server server = const FakeServer(),
    Saver saver = const PlatformSaver(),
    OpenLiveView? liveView,
    OpenDesktopView? desktopView,
    CarriedDrafts? carried,
  }) {
    this.store = ClientStore(
      dispatch: (intent) {
        if (intent is! ViewingIntent) this.dispatched.add(intent);
        this.onDispatch?.call(intent);
      },
      askReset: (email) {
        this.askedReset.add(email);
        return this.answerReset(email);
      },
      signupPolicy: () => this.answerPolicy(),
      joinWaitlist: (email) {
        this.joined.add(email);
        return this.answerJoin(email);
      },
      attach: (name, mediaType, data) {
        this.attached.add(name);
        return this.answerAttach(name, mediaType, data);
      },
      attachIncognito: (chat, name, mediaType, data) =>
          this.answerAttachIncognito(chat, name, mediaType, data),
      exportChat: (chat, parts) {
        this.exported.add((chat: chat, parts: parts));
        return this.answerExport(chat);
      },
      reportReply: (node, note) {
        this.reported.add((node: node, note: note));
        return this.answerReport(node, note);
      },
      sendFeedback: (text, pictures, chat) {
        this.sentFeedback.add((text: text, pictures: pictures, chat: chat));
        return this.answerFeedback(text, pictures, chat);
      },
      appleTransactions: (transactions) {
        this.sentApple.add(transactions);
        return this.answerApple(transactions);
      },
      loadPicture: (file) {
        this.downloaded.add(file.hash);
        return this.answerDownload(file.hash);
      },
      // As the core does, a download fails for bytes its check refuses.
      loadAttached: (file) {
        this.downloaded.add(file.hash);
        return checkedPicture(
          file.mediaType,
          () => this.answerDownload(file.hash),
        );
      },
      fileCalls: const _NoFileCalls(),
      liveView: liveView,
      desktopView: desktopView,
      saver: saver,
      server: server,
      carried: carried,
    );
  }

  /// What the app dispatched, in order, but which chat the user can see,
  /// which a chat pane tells as it shows or goes.
  final List<Intent> dispatched = [];

  /// The name of each file uploaded, in order.
  final List<String> attached = [];

  /// What an upload answers: by default, the file attached at once, with
  /// `hash-<name>` for its hash.
  Attach answerAttach = (name, mediaType, data) async => AttachmentView(
    hash: "hash-$name",
    name: name,
    mediaType: mediaType,
    size: data.length,
  );

  /// What an image added to an incognito chat answers: by default, that it
  /// is added.
  AttachIncognito answerAttachIncognito =
      (chat, name, mediaType, data) async {};

  /// Each chat exported, with the parts asked for, in order.
  final List<({String chat, ExportParts parts})> exported = [];

  /// What an export answers: by default, `<chat>.md`, of the chat's id as
  /// its heading.
  Future<ChatExport> Function(String chat) answerExport = (chat) async =>
      ChatExport(name: "$chat.md", data: utf8.encode("# $chat\n"));

  /// Each reply reported, with its note, in order.
  final List<({String node, String note})> reported = [];

  /// What a report answers: by default, that it was sent.
  ReportReply answerReport = (node, note) async => null;

  /// Each feedback sent, in order.
  final List<({String text, List<Uint8List> pictures, String? chat})>
  sentFeedback = [];

  /// What sending feedback answers: by default, that it was sent.
  SendFeedback answerFeedback = (text, pictures, chat) async => null;

  /// Each call's transactions sent to lexe.bot from Apple, in order.
  final List<List<String>> sentApple = [];

  /// What sending them answers: by default, each credited.
  AppleTransactions answerApple = (transactions) async => [
    for (final _ in transactions) AppleOutcome.credited,
  ];

  /// Each picture downloaded through the core's check, by hash, in order.
  final List<String> downloaded = [];

  /// What such a download answers: by default, that it failed.
  Future<Uint8List> Function(String hash) answerDownload = (_) async =>
      throw const FormatException("No download here");

  /// Each address a reset link was asked for, in order.
  final List<String> askedReset = [];

  /// What asking for a reset link answers: by default, that it was mailed.
  Future<ErrorView?> Function(String email) answerReset = (_) async => null;

  /// What asking whether signing up needs an invite answers: by default,
  /// that lexe.bot couldn't say.
  Future<SignupPolicy?> Function() answerPolicy = () async => null;

  /// Each address that joined the waiting list, in order.
  final List<String> joined = [];

  /// What joining the waiting list answers: by default, that it was mailed.
  Future<ErrorView?> Function(String email) answerJoin = (_) async => null;
  late final ClientStore store;

  /// Called as each intent is sent, after it is recorded.
  void Function(Intent intent)? onDispatch;

  void apply(Update update) => this.store.apply(update);

  /// Signed in, with two chats, a cloud home and a machine home.
  void signIn() {
    this.apply(
      const SessionUpdate(session: ReadySessionView(account: readyAccount)),
    );
    this.apply(ChatsUpdate(chats: [chatSummary("a", "Look at my notes")]));
    this.apply(const HomesUpdate(homes: homes));
    this.apply(
      const CreditsUpdate(
        credits: CreditsView(
          balanceMicro: 12340000,
          balance: "12,340 credits",
          worth: r"1,000 credits are worth $1.",
          summary: CreditsSummary(
            left: 15340,
            standing: NormalCreditsStanding(),
            action: CreditsAction.buyCredits,
            plan: EndsCreditsPlan(at: 1795046400),
            planPrice: UsdCreditsPlanPrice(amount: r"$25"),
            planWeeklyCredits: 5000,
            weeklyLeft: 3000,
            saved: 12340,
            owed: 0,
            computerSpent: false,
          ),
          plan: PlanView(
            name: "lexe.bot",
            allowance: AllowanceView(
              size: "5,000",
              left: "3,000",
              percentUsed: 40,
              usedUp: false,
              resetsAt: 1794700800,
            ),
            standing: ActivePlanStanding(
              until: 1795046400,
              renews: true,
              free: false,
            ),
          ),
          can: CanView(connectWallet: true, addCard: false, invoice: false),
          offer: OfferView(
            planPrice: "\$25",
            allowance: "5,000 credits",
            topUpMinCents: 1000,
            topUpMin: "\$10",
            topUpDefaultCents: 2500,
            topUpDefault: "\$25",
            topUpMaxCents: 100000,
            topUpMax: "\$1,000",
            lexeReadOnly: false,
            planFreeMonths: 0,
            weekly: "5,000 weekly credits",
          ),
          methods: MethodsView(wallets: []),
        ),
      ),
    );
  }

  /// Opens chat `a`, with `blocks`.
  void openChat(List<Block> blocks) {
    this.apply(const ChatUpdate(chat: chatView));
    this.apply(
      BlocksUpdate(
        chat: "a",
        keys: [for (final block in blocks) block.key],
        blocks: blocks,
      ),
    );
  }
}

/// An unlocked account, its log live.
const AccountView readyAccount = AccountView(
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
    state: LiveSyncState(),
    withheld: 0,
    forged: 0,
    firstSync: false,
  ),
);

/// The ready account, with the sync `state`, in its first sync or not.
SessionUpdate syncing(SyncState state, {bool firstSync = false}) =>
    SessionUpdate(
      session: ReadySessionView(
        account: AccountView(
          number: readyAccount.number,
          emailRefused: false,
          changingPassword: false,
          noRecoveryCode: false,
          fileCache: FileCache.mb100,
          modelConsent: true,
          sendsFeedback: true,
          erases: false,
          erasesEntries: false,
          sync_: SyncView(
            state: state,
            withheld: 0,
            forged: 0,
            firstSync: firstSync,
          ),
        ),
      ),
    );

/// The ready account, where lexe.bot `erases` what is deleted or not, and a
/// memory's `entries` too or not.
SessionUpdate erasing(bool erases, {bool entries = false}) => SessionUpdate(
  session: ReadySessionView(
    account: AccountView(
      number: readyAccount.number,
      emailRefused: false,
      changingPassword: false,
      noRecoveryCode: false,
      fileCache: FileCache.mb100,
      modelConsent: true,
      sendsFeedback: true,
      erases: erases,
      erasesEntries: entries,
      sync_: readyAccount.sync_,
    ),
  ),
);

/// A device's checks of the hosts, before it made any, and before its cloud
/// home reported its checkers.
const VerificationView unverified = VerificationView(
  cloudHome: HostCheckView(),
  keyHost: HostCheckView(),
  enclavesSince: "0.0.53",
  computer: false,
  verifyUrl: "https://lexe.cloud.test/verify",
  logUrl: "https://lexe.cloud.test/transparency",
);

/// What the user set about themselves, before they set anything.
const AboutView aboutNothing = AboutView(maxNameChars: 60);

/// The send setting, off, without its words.
const SendView sendAsk = SendView(
  mode: SendMode.ask,
  label: "",
  detail: "",
  mail: "",
  confirm: ConfirmView(title: "", body: "", action: ""),
);

ChatSummary chatSummary(
  String id,
  String title, {
  bool pending = false,
  bool held = true,
}) => ChatSummary(
  id: id,
  home: "cloud",
  title: title,
  updatedAt: DateTime(2026, 11, 13, 9).millisecondsSinceEpoch,
  run: RunView.idle,
  pending: pending,
  held: held,
  unread: false,
);

const ChatView chatView = ChatView(
  id: "a",
  home: "cloud",
  title: "Look at my notes",
  run: RunView.idle,
  modelQuiet: false,
  pending: false,
  held: true,
  browser: false,
);

/// The plain page's suggestions, as the client gives them on a home that
/// has connected nothing.
const suggestions = [
  "Help me understand my blood test results",
  "What should I check before I sign a job offer?",
  "Help me log my mood every night",
];

const List<HomeView> homes = [
  HomeView(
    id: "cloud",
    kind: HomeKind.cloud,
    name: "Cloud",
    selected: true,
    connections: [],
    connectors: [],
    connect: HomeConnectView(),
    newChat: PlainNewChatView(suggestions: suggestions),
    files: HomeFilesView(changesFiles: false, hasTrash: false),
    memory: MemoryView(text: "", entries: [], len: 0, maxLen: 8000),
    secrets: HomeSecretsView(kept: [], setsUses: false),
    state: AsleepHomeState(),
  ),
  HomeView(
    id: "laptop",
    kind: HomeKind.machine,
    name: "Work laptop",
    selected: false,
    connections: [],
    connectors: [],
    connect: HomeConnectView(),
    newChat: PlainNewChatView(suggestions: suggestions),
    files: HomeFilesView(changesFiles: false, hasTrash: false),
    memory: MemoryView(text: "", entries: [], len: 0, maxLen: 8000),
    secrets: HomeSecretsView(kept: [], setsUses: false),
    state: UnpairedHomeState(pairing: NeedsCodePairingState()),
  ),
];

/// The home of `kind` in [homes], whose way to the models is `level`, as
/// its checker's `enclave` says, and selected for new chats if `selected`.
HomeView homeAt(
  HomeKind kind,
  PrivacyLevelView? level, {
  EnclaveCheckView? enclave,
  bool enforces = false,
  bool? selected,
  bool incognito = false,
  HomeState? state,
}) {
  final home = homes.firstWhere((home) => home.kind == kind);
  return HomeView(
    id: home.id,
    kind: home.kind,
    name: home.name,
    selected: selected ?? home.selected,
    connections: home.connections,
    connectors: home.connectors,
    connect: home.connect,
    newChat: home.newChat,
    files: home.files,
    memory: home.memory,
    secrets: home.secrets,
    state: state ?? home.state,
    level: level,
    enforcesTeeOnly: enforces,
    enclave: enclave,
    incognito: incognito,
  );
}

/// The cloud home of [homes] in `state`, which has `files`.
HomeView cloudWith(
  HomeFilesView files, {
  HomeState state = const OnlineHomeState(computer: ComputerView.ready),
}) {
  final home = homes.first;
  return HomeView(
    id: home.id,
    kind: home.kind,
    name: home.name,
    selected: home.selected,
    connections: home.connections,
    connectors: home.connectors,
    connect: home.connect,
    newChat: home.newChat,
    files: files,
    memory: home.memory,
    secrets: home.secrets,
    state: state,
  );
}

/// The file "notes/a.txt", which holds `text` at `version`, and may be edited.
FileView textFile(String text, {String version = "v1", FileSaveState? save}) =>
    FileView(
      path: "notes/a.txt",
      askedPath: "notes/a.txt",
      name: "a.txt",
      state: TextFileState(size: utf8.encode(text).length, text: text),
      version: version,
      editable: true,
      save: save,
    );

/// [chatView] at `level`, on the home `home`.
ChatView chatAt(PrivacyLevelView? level, {String home = "cloud"}) => ChatView(
  id: chatView.id,
  home: home,
  title: chatView.title,
  run: chatView.run,
  modelQuiet: chatView.modelQuiet,
  pending: chatView.pending,
  held: chatView.held,
  browser: chatView.browser,
  level: level,
);

/// [homes], with the cloud home's state and optional overrides, and the
/// selected home for new chats.
List<HomeView> cloudIn(
  HomeState state, {
  String selected = "cloud",
  DiskView? disk,
  DeletionView? deletion,
  MemoryView? memory,
}) => [
  for (final home in homes)
    HomeView(
      id: home.id,
      kind: home.kind,
      name: home.name,
      selected: home.id == selected,
      connections: home.connections,
      connectors: home.connectors,
      connect: home.connect,
      newChat: home.newChat,
      files: home.files,
      memory: home.kind == HomeKind.cloud ? memory ?? home.memory : home.memory,
      secrets: home.secrets,
      state: home.kind == HomeKind.cloud ? state : home.state,
      disk: home.kind == HomeKind.cloud ? disk : null,
      deletion: home.kind == HomeKind.cloud ? deletion : null,
    ),
];

/// A halt, in words that stand for the core's.
const HaltView halt = HaltView(
  title: "The core's title",
  body: "The core's body.",
  action: "The core's action",
  confirm: "The core's question?",
);

/// A message of the user's, or one that a client sent for them to go on from
/// a turn cut off if it `continues`, whose request cost `cost`.
Block userBlock(
  String key,
  String text, {
  bool continues = false,
  CostView? cost,
}) => Block(
  key: key,
  at: 1,
  content: UserBlockContent(
    node: "node-$key",
    text: text,
    shown: const [],
    attachments: const [],
    mine: true,
    continues: continues,
    cost: cost,
  ),
);

/// What the fake's research request costs.
const CostView researchCost = CostView(
  credits: "167 credits",
  searches: 2,
  searchCredits: "150",
  modelCredits: "17",
);

Block replyBlock(String key, String text, {bool streaming = false}) => Block(
  key: key,
  at: streaming ? null : 2,
  content: AssistantBlockContent(
    node: "node-$key",
    markdown: [
      ParagraphMdBlock(inlines: [TextInline(text: text)]),
    ],
    streaming: streaming,
    model: streaming ? "" : "deepseek-v4.1-flash",
  ),
);

/// Stands in for `url_launcher`'s platform: records each link the app would
/// open, and opens none.
class RecordingLauncher extends UrlLauncherPlatform {
  RecordingLauncher({this.refused = const []});

  /// The schemes no app takes, whose links don't open.
  final List<String> refused;

  final List<String> opened = [];

  @override
  LinkDelegate? get linkDelegate => null;

  @override
  Future<bool> launchUrl(String url, LaunchOptions options) async {
    this.opened.add(url);
    if (this.refused.contains(Uri.parse(url).scheme)) {
      throw PlatformException(
        code: "ACTIVITY_NOT_FOUND",
        message: "No Activity found to handle intent { $url }",
      );
    }
    return true;
  }
}

/// Calls on files, which no test of a store with no client makes.
class _NoFileCalls implements FileCalls {
  const _NoFileCalls();

  @override
  Never noSuchMethod(Invocation invocation) =>
      throw UnimplementedError("No calls on files here");
}

/// The text of each copy to the clipboard, in order.
List<String> copies(WidgetTester tester) {
  final copied = <String>[];
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    SystemChannels.platform,
    (call) async {
      if (call.method == "Clipboard.setData") {
        copied.add((call.arguments as Map)["text"] as String);
      }
      return null;
    },
  );
  return copied;
}
