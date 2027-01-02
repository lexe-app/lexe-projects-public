// The app's copy of the client's views. It applies each batch of updates the
// client sends, and widgets listen to the parts they show.

import 'dart:async'
    show Completer, StreamController, scheduleMicrotask, unawaited;
import 'dart:io' show FileSystemException;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show AppClient, ChatExport, FailedCallException;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AddressConnectTarget,
        AgainConnectTarget,
        AnotherConnectTarget,
        AppleOutcome,
        ApprovalBlockContent,
        ApprovalMode,
        AssistantBlockContent,
        AttachmentView,
        Block,
        BlocksUpdate,
        BotsUpdate,
        BotsView,
        ChatSummary,
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        ComposerUpdate,
        ConnectConnectorIntent,
        ConnectFlowView,
        ConnectIntent,
        ConnectTarget,
        CreditHistoryUpdate,
        CreditHistoryView,
        CreditsUpdate,
        CreditsView,
        CutTurnOutcome,
        DismissConnectionIntent,
        EffectBlockContent,
        EndIncognitoIntent,
        ErrorKind,
        ErrorUpdate,
        ErrorView,
        ExportParts,
        FailedSessionView,
        FileShareView,
        HandOverBlockContent,
        HomeView,
        HomesUpdate,
        Intent,
        ListedConnectTarget,
        LiveSyncState,
        LockedSessionView,
        ModelView,
        ModelsUpdate,
        OffSearchView,
        OfferBlockContent,
        OpenChatIntent,
        OpenConnectState,
        OpeningNewChatView,
        PasswordChangedUpdate,
        PendingSendBlockContent,
        PrivacyChangeView,
        PrivacyView,
        QuestionBlockContent,
        ReadySessionView,
        ReasoningBlockContent,
        RecoveryCodeSessionView,
        RoutineView,
        RoutinesUpdate,
        RunView,
        SearchUpdate,
        SearchView,
        SendMode,
        SessionUpdate,
        SessionView,
        SetNewChatEffortIntent,
        SetPrivacyIntent,
        SetSettingsIntent,
        SettingsUpdate,
        SettingsView,
        ShowBranchIntent,
        SignedOutSessionView,
        SignupPolicy,
        StartingConnectState,
        SummaryBlockContent,
        ToolCallBlockContent,
        ToolStatus,
        TurnEndBlockContent,
        UnsentUpdate,
        Update,
        UserBlockContent,
        ViewingIntent;
import 'package:flutter/foundation.dart';
import 'package:lexe_bot/connections.dart' show startsAgain;
import 'package:lexe_bot/desktop_view.dart' show OpenDesktopView;
import 'package:lexe_bot/files.dart' show changesFiles;
import 'package:lexe_bot/live_view.dart' show OpenLiveView;
import 'package:lexe_bot/models.dart' show ModelOptions;
import 'package:lexe_bot/privacy.dart' as privacy;
import 'package:lexe_bot/transfers.dart'
    show ClientFileCalls, FileCalls, PlatformSaver, Saver, Transfers, saveFile;
import 'package:lexe_bot/updater.dart' show CarriedDrafts;
import 'package:lexe_bot/widget/attached.dart'
    show
        AttachedPictures,
        PictureThumbnails,
        checkedPicture,
        isPicture,
        pictureTypes;
import 'package:lexe_bot/widget/markdown.dart' show openLink, pageLink;
import 'package:lexe_bot/widget/pick_menu.dart' show PickWaits;

/// Text for a composer, by the key of its [ClientStore.drafts].
typedef ComposerText = ({String draft, String text});

/// A block to show at the top of chat `chat`'s list, by its key: a search
/// hit's message, marked, or the message a switch of versions hangs from.
typedef BlockJump = ({String chat, String key, bool mark});

/// Seals a file and uploads it: what a message needs to carry it. Throws a
/// [FailedCallException] with why it couldn't.
typedef Attach =
    Future<AttachmentView> Function(
      String name,
      String mediaType,
      Uint8List data,
    );

/// Adds an image to incognito chat `chat`'s draft, which the client holds in
/// memory. Throws a [FailedCallException] with why it couldn't.
typedef AttachIncognito =
    Future<void> Function(
      String chat,
      String name,
      String mediaType,
      Uint8List data,
    );

/// Makes chat `chat`'s Markdown file, which holds `parts` besides its
/// messages. Throws a [FailedCallException] with why it couldn't.
typedef ExportChat =
    Future<ChatExport> Function(String chat, ExportParts parts);

/// Reports reply `node` to Lexe with `note`: why it couldn't, if it
/// couldn't.
typedef ReportReply = Future<ErrorView?> Function(String node, String note);

/// Sends Lexe feedback of `text`, `pictures`, each a picture's file, and
/// chat `chat` if the user included it: why it couldn't, if it couldn't.
typedef SendFeedback =
    Future<ErrorView?> Function(
      String text,
      List<Uint8List> pictures,
      String? chat,
    );

/// Sends lexe.bot Apple's signed `transactions`, and gives what became of
/// each, in order. Throws a [FailedCallException] with why it couldn't.
typedef AppleTransactions =
    Future<List<AppleOutcome>> Function(List<String> transactions);

/// One home in one unlocked session. A new flow gets a new identity even
/// if Flutter never drew the intervening dismissal or completion.
class _SignIn {
  Object revision = Object();
  bool dismissed = false;
  bool Function(ConnectFlowView)? pending;

  void start(HomeView home, Intent intent, {required bool autoOpen}) {
    this.revision = Object();
    this.dismissed = false;
    this.pending = autoOpen ? _autoOpen(home, intent) : null;
  }

  void dismiss() {
    this.revision = Object();
    this.pending = null;
    this.dismissed = true;
  }

  /// The newly opened flow, if this device approved an automatic launch.
  ConnectFlowView? update(ConnectFlowView? before, ConnectFlowView? flow) {
    // Another home's update repeats this home's idle or starting state.
    if (before == flow) return null;
    this.revision = Object();
    if (startsAgain(flow)) this.dismissed = false;

    final matches = this.pending;
    if (matches == null) return null;
    // Clearing an earlier failure may race the new approval.
    if (flow == null && startsAgain(before)) return null;
    if (flow == null || flow.pasted || !matches(flow)) {
      this.pending = null;
      return null;
    }
    if (flow.state is StartingConnectState) return null;
    this.pending = null;
    return flow.state is OpenConnectState ? flow : null;
  }
}

// Match what the client shows of a target without retaining the intent,
// which may carry a token or the full address of a server.
String? _connectorName(HomeView home, ConnectTarget target) => switch (target) {
  ListedConnectTarget(:final key) =>
    home.connect.listed?.where((s) => s.key == key).firstOrNull?.name ?? key,
  AgainConnectTarget(:final connector) =>
    home.connectors.where((c) => c.id == connector).firstOrNull?.name,
  // The core cleans the typed name before it shows it on the flow.
  AnotherConnectTarget() => null,
  AddressConnectTarget(:final name) => name,
};

bool Function(ConnectFlowView)? _autoOpen(HomeView home, Intent intent) {
  if (intent case ConnectIntent(:final provider, :final grants)) {
    return (flow) =>
        flow.connector == null &&
        flow.provider == provider &&
        listEquals(flow.grants, grants);
  }
  if (intent case ConnectConnectorIntent(:final target, token: null)) {
    if (target is AnotherConnectTarget) {
      // Like the web, keep the name the core gives this flow at Starting.
      // The store consumes Starting in dispatch order and skips one if
      // a later submission for this home owns the launch.
      String? name;
      return (flow) {
        final connector = flow.connector;
        if (connector == null) return false;
        if (flow.state is StartingConnectState) name ??= connector;
        return name == connector;
      };
    }
    if (target case AddressConnectTarget(
      :final url,
      :final name,
    ) when name == null || name.trim().isEmpty) {
      // The client preserves case and IPv6 brackets. Rebuild just the
      // host as an authority so Dart includes the brackets too.
      final host = Uri.tryParse(url.trim())?.host;
      if (host == null || host.isEmpty) return null;
      final authority = Uri(host: host).authority;
      return (flow) => flow.connector?.toLowerCase() == authority;
    }
    final name = _connectorName(home, target);
    if (name != null) return (flow) => flow.connector == name;
  }
  return null;
}

/// A picked reasoning effort; null is the model's default.
typedef PickedEffort = ({String? level});

/// What a new chat's first message carries: the model picked for it, the
/// effort its menu shows, and whether the menu names one.
typedef NewChatPicks = ({String? model, String? effort, bool namesEffort});

/// Holds what the client last said of each view, and sends it intents.
class ClientStore {
  /// A store that sends intents to `dispatch`, and applies each batch of
  /// updates that `nextUpdates` returns until it returns none. With no
  /// `nextUpdates`, it applies only the updates passed to [apply]. It starts
  /// with the drafts that a restart into an update `carried`.
  ClientStore({
    required this._dispatch,
    Future<List<Update>> Function()? nextUpdates,
    this._askReset,
    this._signupPolicy,
    this._joinWaitlist,
    this._attach,
    this._attachIncognito,
    this._exportChat,
    this._reportReply,
    this._sendFeedback,
    this._appleTransactions,
    this._loadPicture,
    this._loadAttached,
    this._fileCalls,
    this._liveView,
    this._desktopView,
    this._saver = const PlatformSaver(),
    this.server = const FakeServer(),
    this._onClose,
    CarriedDrafts? carried,
  }) : drafts = {...?carried?.drafts},
       _account = carried?.account,
       _carried = carried?.drafts.keys.toSet() {
    if (nextUpdates != null) unawaited(this._pull(nextUpdates));
  }

  /// A store over `client`, which it lets go when closed. Its downloads go
  /// where `saver` puts them, and its calls on files go through `fileCalls`
  /// if given, else straight to `client`.
  factory ClientStore.client(
    AppClient client, {
    Server server = const FakeServer(),
    FileCalls? fileCalls,
    Saver saver = const PlatformSaver(),
    CarriedDrafts? carried,
  }) => ClientStore(
    dispatch: (intent) => client.dispatch(intent: intent),
    nextUpdates: client.nextUpdates,
    askReset: (email) => client.askReset(email: email),
    signupPolicy: client.signupPolicy,
    joinWaitlist: (email) => client.joinWaitlist(email: email),
    attach: (name, mediaType, data) async {
      final attached = client.attach(
        name: name,
        mediaType: mediaType,
        data: data,
      );
      return (await attached).attachment;
    },
    attachIncognito: (chat, name, mediaType, data) => client.attachIncognito(
      chat: chat,
      name: name,
      mediaType: mediaType,
      data: data,
    ),
    exportChat: (chat, parts) => client.exportChat(chat: chat, parts: parts),
    reportReply: (node, note) => client.reportReply(node: node, note: note),
    sendFeedback: (text, pictures, chat) =>
        client.sendFeedback(text: text, pictures: pictures, chat: chat),
    appleTransactions: (transactions) =>
        client.appleTransactions(transactions: transactions),
    loadPicture: (file) => client.picture(file: file),
    loadAttached: (file) => client.attachedPicture(file: file),
    fileCalls: fileCalls ?? ClientFileCalls(client),
    liveView: (chat, maxWidth) =>
        client.liveView(chat: chat, maxWidth: maxWidth),
    desktopView: (home) => client.desktopView(home: home),
    saver: saver,
    server: server,
    carried: carried,
    onClose: () {
      // Ends the pending call for updates, which holds the client.
      client.close();
      client.dispose();
    },
  );

  /// A store whose client couldn't start: `failed` with `error`, and the
  /// drafts a restart into an update `carried`.
  factory ClientStore.failed(ErrorView error, {CarriedDrafts? carried}) =>
      ClientStore(dispatch: (_) {}, carried: carried)..apply(
        SessionUpdate(
          session: FailedSessionView(error: error, unreadable: false),
        ),
      );

  final void Function(Intent) _dispatch;
  final Future<ErrorView?> Function(String email)? _askReset;
  final Future<SignupPolicy?> Function()? _signupPolicy;
  final Future<ErrorView?> Function(String email)? _joinWaitlist;
  final Attach? _attach;
  final AttachIncognito? _attachIncognito;
  final ExportChat? _exportChat;
  final ReportReply? _reportReply;
  final SendFeedback? _sendFeedback;
  final AppleTransactions? _appleTransactions;
  final Future<Uint8List> Function(AttachmentView file)? _loadPicture;
  final Future<Uint8List> Function(AttachmentView file)? _loadAttached;
  final FileCalls? _fileCalls;
  final OpenLiveView? _liveView;
  final OpenDesktopView? _desktopView;
  final Saver _saver;
  final VoidCallback? _onClose;

  /// The server that the client talks to.
  final Server server;

  /// Signing up takes an invite: the server is staging's.
  bool get asksInvite => switch (this.server) {
    RemoteServer(:final staging) => staging,
    FakeServer() => false,
  };

  /// None until the client's first update.
  final ValueNotifier<SessionView?> session = ValueNotifier(null);
  final ValueNotifier<List<ChatSummary>> chats = ValueNotifier(const []);
  final ValueNotifier<ChatView?> chat = ValueNotifier(null);
  final BlockList blocks = BlockList();
  final ValueNotifier<List<HomeView>> homes = ValueNotifier(const []);
  final ValueNotifier<CreditsView?> credits = ValueNotifier(null);

  /// The credit as last read, which the device keeps. A device that kept
  /// none has none until its first read, and until then no screen shows as
  /// fact that the account has a plan or not.
  CreditsView? get readCredit => this.credits.value;

  /// Null until `openCredits`.
  final ValueNotifier<CreditHistoryView?> creditHistory = ValueNotifier(null);
  final ValueNotifier<List<ModelView>> models = ValueNotifier(const []);

  /// None until the account is unlocked.
  final ValueNotifier<SettingsView?> settings = ValueNotifier(null);
  final ValueNotifier<List<RoutineView>> routines = ValueNotifier(const []);

  /// None until the account is unlocked.
  final ValueNotifier<BotsView?> bots = ValueNotifier(null);
  final ValueNotifier<SearchView> search = ValueNotifier(const OffSearchView());

  /// A plan lapse leaves an explicit pick in place until the user changes it.
  final ValueNotifier<String?> newChatModel = ValueNotifier(null);

  /// The reasoning effort picked for a new chat, whose `level` is null for
  /// the model's default; none until one is picked. Leaving the new chat
  /// forgets it.
  final ValueNotifier<PickedEffort?> newChatEffort = ValueNotifier(null);

  /// A successful mail connection can send the first message itself.
  /// Rust lists the request, opens it, then retires the opening.
  String? _firstRequest;

  /// The block that the chat [openChat] opened goes to, or the message whose
  /// version the user switched to, until the chat's list takes it.
  final ValueNotifier<BlockJump?> jump = ValueNotifier(null);

  /// The version the user last switched to, by the node it begins with, until
  /// the open chat shows it, or until its turn shows open, as the client then
  /// drops the switch.
  ({String chat, String node})? _switched;

  /// Each chat's unsent text in the composer, by its id, until the chat is
  /// deleted or the account gone; a new chat's under "".
  final Map<String, String> drafts;

  /// Each composer's files, by the key of its draft, kept until sent.
  final Map<String, ValueNotifier<List<ComposerFile>>> _files = {};

  /// The account whose drafts the store keeps: the one the last session
  /// named, or none once signed out. Before the first, the one whose drafts
  /// a restart into an update carried.
  String? _account;

  /// The keys of the drafts that a restart into an update carried, until
  /// the list of chats is first complete.
  Set<String>? _carried;

  /// The updates applied in a row with the session ready and its sync live.
  int _liveUpdates = 0;

  /// What keeps something of each chat, as a copy of its draft, and forgets
  /// it with the store.
  final Set<ValueChanged<Set<String>?>> _forgetters = {};

  final StreamController<ComposerText> _composer = StreamController.broadcast(
    sync: true,
  );
  final StreamController<ErrorView> _errors = StreamController.broadcast();
  final StreamController<PasswordChangedUpdate> _passwordChanged =
      StreamController.broadcast(sync: true);

  /// Text the client put in a composer's draft: a rewound message's, or a
  /// refused send's.
  Stream<ComposerText> get composer => this._composer.stream;

  /// Failures that no view shows, for a moment's notice.
  Stream<ErrorView> get errors => this._errors.stream;

  final List<bool Function(ErrorView error)> _takers = [];

  /// Offers each of the client's errors to `take` before [errors] gets it,
  /// for what says its own failure where its user looks: [errors] doesn't
  /// get one that `take` takes. Gives what stops it.
  VoidCallback takeErrors(bool Function(ErrorView error) take) {
    this._takers.add(take);
    return () => this._takers.remove(take);
  }

  /// Gives `error` to the first of [_takers] that takes it, else to [errors].
  void _tell(ErrorView error) {
    // A taker may stop taking as it takes.
    for (final take in this._takers.toList()) {
      if (take(error)) return;
    }
    this._errors.add(error);
  }

  /// How each `change_password` ended.
  Stream<PasswordChangedUpdate> get passwordChanged =>
      this._passwordChanged.stream;

  final Map<String, _SignIn> _signIns = {};

  /// Keys for consent and for the controls of a particular flow.
  Object? connectionKey(String home) => this._signIns[home];
  Object? flowKey(String home) => this._signIns[home]?.revision;

  // The client emits Starting or an untagged refusal in dispatch order.
  // Only the last intent can reopen its step, which may hold a typed token.
  final _awaitingConnect = <({String home, bool opening})>[];
  ValueChanged<ErrorView>? _refusal;

  void dispatch(Intent intent) => this._send(intent);

  /// A step can handle its own refusal. The opening uses [errors].
  void connect(
    Intent intent,
    ValueChanged<ErrorView>? refused, {
    bool autoOpen = true,
  }) => this._send(intent, refused: refused, autoOpen: autoOpen);

  void _send(
    Intent intent, {
    ValueChanged<ErrorView>? refused,
    bool autoOpen = true,
  }) {
    this._refusal = null;
    if (intent
        case ConnectIntent(:final home) ||
            ConnectConnectorIntent(:final home)) {
      final opening =
          refused == null && intent is ConnectIntent && intent.opening != null;
      this._awaitingConnect.add((home: home, opening: opening));
      this._refusal = refused;
      if (this.home(home) case final view?) {
        this._signIns[home]?.start(view, intent, autoOpen: autoOpen);
      }
    }
    if (intent case DismissConnectionIntent(:final home)) {
      this._signIns[home]?.dismiss();
    }
    if (intent case ShowBranchIntent(:final chat, :final node)) {
      this._switched = (chat: chat, node: node);
    }
    // A jump left pending doesn't carry over to a chat opened after it.
    if (intent is OpenChatIntent) {
      // A phone's list of chats opens none, so no `ChatUpdate` tells of it.
      this.newChatEffort.value = null;
      this.jump.value = null;
      this._switched = null;
    }
    this._dispatch(intent);
  }

  // The outgoing phone page can overlap its replacement during a pop.
  final Set<Object> _viewers = {};

  /// Clear the viewed chat only when the last visible pane leaves.
  void viewing(Object pane, String? chat) {
    if (chat == null) {
      this._viewers.remove(pane);
      if (this._viewers.isNotEmpty) return;
    } else {
      this._viewers.add(pane);
    }
    this.dispatch(ViewingIntent(chat: chat));
  }

  /// Opens chat `chat`, or a new chat, at block `at` if it shows it, else at
  /// its end.
  void openChat(String? chat, {String? at}) {
    this.dispatch(OpenChatIntent(chat: chat));
    if (chat != null && at != null) {
      this.jump.value = (chat: chat, key: at, mark: true);
    }
  }

  /// The home knows the ordinary default only.
  String? get firstModel => this.newChatModel.value ?? this.unlockedDefault;

  /// What a new chat's first message carries: the model and the
  /// effort that the effort's menu shows, which is none for "Default" and
  /// while it names none; and whether the menu names its effort, for none
  /// to be the model's default then.
  NewChatPicks get newChatPicks {
    final named = this.effortWaits(null) != PickWaits.unnamed;
    final effort = this.effortOf(null);
    final efforts = this.effortsOf(this.modelOf(null), this.selectedHome);
    return (
      model: this.firstModel,
      effort: named && efforts.contains(effort) ? effort : null,
      namesEffort: named,
    );
  }

  /// Takes [newChatPicks] for a new chat's first message, which leaves none
  /// for the chat after it.
  NewChatPicks takeNewChatPicks() {
    final picks = this.newChatPicks;
    this._clearPicks();
    return picks;
  }

  void _clearPicks() {
    this.newChatModel.value = null;
    this.newChatEffort.value = null;
  }

  /// Picks effort `level`, null for the default, for the next new chat. The
  /// core writes it as the settings' for new chats too, unless they fix
  /// theirs.
  void pickNewChatEffort(String? level) {
    this.newChatEffort.value = (level: level);
    this.dispatch(SetNewChatEffortIntent(effort: level));
  }

  PrivacyView? get privacyControls => privacy.allHomesEnforce(this.homes.value)
      ? this.settings.value?.privacy
      : null;

  void setPrivacy(PrivacyView shown, PrivacyChangeView change) =>
      this.dispatch(SetPrivacyIntent(seen: shown.seen, change: change));

  /// Writes the given settings, and the rest as the store has them now,
  /// which another device may have changed while a confirmation was open.
  /// `model` names the model for new chats by its id. Writes nothing before
  /// the settings come.
  void setSettings({
    String? model,
    bool? modelFixed,
    ApprovalMode? mode,
    SendMode? send,
    bool? memory,
  }) {
    final now = this.settings.value;
    if (now == null) return;
    this.dispatch(
      SetSettingsIntent(
        model: model ?? now.model,
        modelFixed: modelFixed ?? now.modelFixed,
        mode: mode ?? now.mode,
        send: send ?? now.send.mode,
        memory: memory ?? now.memory,
      ),
    );
  }

  /// Asks lexe.bot to mail `email` a link that resets its account, if an
  /// account has this address. Gives why it couldn't ask, if it couldn't.
  /// Only a store over a client can.
  Future<ErrorView?> askReset(String email) => this._askReset!(email);

  /// Whether signing up needs an invite: none if lexe.bot couldn't say, or
  /// the store is over no client.
  Future<SignupPolicy?> signupPolicy() async => this._signupPolicy?.call();

  /// Asks lexe.bot to mail `email` a link that confirms its place on the
  /// waiting list. Gives why it couldn't ask, if it couldn't. Only a store
  /// over a client can.
  Future<ErrorView?> joinWaitlist(String email) => this._joinWaitlist!(email);

  /// The files in the composer of draft `draft`, in the order attached.
  ValueListenable<List<ComposerFile>> files(String draft) =>
      this._filesOf(draft);

  ValueNotifier<List<ComposerFile>> _filesOf(String draft) =>
      this._files.putIfAbsent(draft, () => ValueNotifier(const []));

  /// Uploads the file `name` of `size` bytes for the composer of draft
  /// `draft`, which shows it uploading at once, then attached or why it
  /// failed. It reads the file with `read` only once the files attached
  /// before it are uploaded, as the client uploads one at a time, so that
  /// one file's bytes are held at a time. Only a store over a client can.
  Future<void> attach(
    String draft, {
    required String name,
    required int size,
    required String mediaType,
    required Future<Uint8List> Function() read,
  }) {
    final file = ComposerFile(
      name: name,
      size: size,
      mediaType: mediaType,
      read: read,
    );
    final files = this._filesOf(draft);
    files.value = [...files.value, file];
    return this._upload(files, file);
  }

  /// Uploads `file` of the composer of draft `draft` again, in its place,
  /// if it failed and can be read again.
  Future<void> retryFile(String draft, ComposerFile file) {
    final files = this._filesOf(draft);
    final shown = files.value.any((other) => identical(other, file));
    if (!shown || !file.canRetry) return Future.value();
    final again = file.withState(const UploadingFile());
    files.value = [
      for (final other in files.value) identical(other, file) ? again : other,
    ];
    return this._upload(files, again);
  }

  /// Uploads `file`, of `files`, once the uploads asked for before it are
  /// done, and puts it in its place attached or failed.
  Future<void> _upload(
    ValueNotifier<List<ComposerFile>> files,
    ComposerFile file,
  ) {
    // A file removed before it uploads isn't read, and stays removed.
    bool shown() => !this.isClosed && files.value.contains(file);
    final upload = this._uploads.then((_) async {
      if (!shown()) return;
      FileState state;
      try {
        final picked = await file.read!();
        if (!shown()) return;
        // The picker can give us a path or a buffer that changes later.
        final picture = pictureTypes.contains(file.mediaType);
        final data = picture
            ? Uint8List.fromList(picked).asUnmodifiableView()
            : picked;
        final attachment = await this._attach!(file.name, file.mediaType, data);
        if (!shown()) return;
        if (picture && isPicture(attachment.mediaType, data)) {
          this._keepAttachedHere(attachment, data);
        }
        state = AttachedFile(attachment);
      } on FailedCallException catch (e) {
        state = FailedFile(e.error.message);
      } on Exception catch (e) {
        state = FailedFile("The file couldn't be attached. Reason: $e");
      }
      if (!shown()) return;
      files.value = [
        for (final other in files.value)
          identical(other, file) ? other.withState(state) : other,
      ];
    });
    this._uploads = upload;
    return upload;
  }

  /// The last upload asked for, which the next waits for.
  Future<void> _uploads = Future.value();

  /// Takes `file` out of the composer of draft `draft`.
  void removeFile(String draft, ComposerFile file) {
    final files = this._filesOf(draft);
    files.value = [...files.value.where((shown) => !identical(shown, file))];
  }

  /// Empties the composer of draft `draft` of its files.
  void clearFiles(String draft) => this._filesOf(draft).value = const [];

  /// Adds an image to incognito chat `chat`'s draft, which the client holds
  /// and [ChatView.incognito] shows. Throws a [FailedCallException] with why
  /// it couldn't. Only a store over a client can.
  Future<void> attachIncognito(
    String chat,
    String name,
    String mediaType,
    Uint8List data,
  ) => this._attachIncognito!(chat, name, mediaType, data);

  /// Whether the home that new chats go to offers incognito chats.
  bool get offersIncognito => this.selectedHome?.incognito ?? false;

  /// Whether an incognito chat exists, which closing the app would lose.
  bool get hasIncognito => this.chats.value.any((chat) => chat.incognito);

  /// Ends every incognito chat. Completes once the client has.
  Future<void> endIncognito() async {
    for (final chat in this.chats.value) {
      if (chat.incognito) this.dispatch(EndIncognitoIntent(chat: chat.id));
    }
    if (!this.hasIncognito) return;
    final ended = Completer<void>();
    void check() {
      if (!this.hasIncognito && !ended.isCompleted) ended.complete();
    }

    this.chats.addListener(check);
    await ended.future;
    this.chats.removeListener(check);
  }

  /// Saves chat `chat` as a Markdown file that holds `parts`, which the
  /// client makes from what this device holds, where the saver places it:
  /// in the save dialog on a desktop, by the share sheet on a phone. A
  /// failure shows in [errors], but a dialog closed with no place chosen is
  /// no failure. Only a store over a client can.
  Future<void> exportChat(String chat, ExportParts parts) async {
    final ErrorView error;
    try {
      final export = await this._exportChat!(chat, parts);
      return await saveFile(this._saver, export.name, export.data);
    } on FailedCallException catch (e) {
      error = e.error;
    } on Exception catch (e) {
      final message = "The chat couldn't be saved. Reason: ${_reason(e)}";
      error = ErrorView(kind: ErrorKind.other, message: message);
    }
    if (!this.isClosed) this._errors.add(error);
  }

  /// Why a save failed, for the user.
  static String _reason(Exception e) => switch (e) {
    FileSystemException(:final osError, :final message) =>
      osError?.message ?? message,
    _ => "$e",
  };

  /// Reports reply `node` to Lexe with `note`, which may be empty. Gives why
  /// it couldn't, if it couldn't. Only a store over a client can.
  Future<ErrorView?> reportReply(String node, String note) =>
      this._reportReply!(node, note);

  /// Sends Lexe feedback, as [SendFeedback]: null where the client can't, as
  /// the account says, or the store has no client, so that the UI offers
  /// none.
  SendFeedback? get sendFeedback => switch (this.session.value) {
    ReadySessionView(:final account) when account.sendsFeedback =>
      this._sendFeedback,
    _ => null,
  };

  /// Sends lexe.bot Apple's signed `transactions`, as [AppleTransactions].
  /// Only a store over a client can.
  Future<List<AppleOutcome>> appleTransactions(List<String> transactions) =>
      this._appleTransactions!(transactions);

  /// Has [close] call `close` first, for what follows the store.
  void closeWith(VoidCallback close) => this._closers.add(close);
  final List<VoidCallback> _closers = [];

  /// The most pictures kept, each at most 1 MiB.
  static const _maxPictures = 32;

  /// The pictures kept, by hash, the one drawn last at the end.
  final Map<String, Future<Uint8List>> _pictures = {};

  /// Picture `file`'s bytes, downloaded unless it is kept, as the core's
  /// check passes them: it fails for bytes a device mustn't draw. Only a
  /// store over a client can.
  Future<Uint8List> picture(AttachmentView file) {
    final hash = file.hash;
    var picture = this._pictures.remove(hash);
    if (picture == null) {
      final download = picture = this._loadPicture!(file);
      // A failed download is forgotten, so that the card shown again
      // retries.
      unawaited(
        download.then(
          (_) {},
          onError: (Object _) {
            if (this._pictures[hash] == download) this._pictures.remove(hash);
          },
        ),
      );
    }
    this._pictures[hash] = picture;
    if (this._pictures.length > _maxPictures) {
      this._pictures.remove(this._pictures.keys.first);
    }
    return picture;
  }

  PictureThumbnails? _thumbnails;
  PictureThumbnails get thumbnails => this._thumbnails ??= PictureThumbnails(
    local: this._localPicture,
    download: this._loadAttached,
  );

  /// The pictures that messages carry, scoped to the open chat.
  AttachedPictures? _attached;
  AttachedPictures get attached => this._attached ??= AttachedPictures(
    save: this.savePicture,
    thumbnails: this.thumbnails,
  );

  void _leavePictures() {
    this._attached?.closed.value = true;
    this._attached = null;
  }

  /// Checked upload bytes, oldest first. Eviction leaves the same verified
  /// download path as for a picture sent from another device.
  final Map<String, ({String mediaType, Uint8List data})> _attachedHere = {};

  void _keepAttachedHere(AttachmentView file, Uint8List data) {
    this._attachedHere.remove(file.hash);
    this._attachedHere[file.hash] = (mediaType: file.mediaType, data: data);
    var bytes = this._attachedHere.values.fold<int>(
      0,
      (sum, picture) => sum + picture.data.length,
    );
    while (this._attachedHere.length > 64 || bytes > (32 << 20)) {
      bytes -= this._attachedHere
          .remove(this._attachedHere.keys.first)!
          .data
          .length;
    }
  }

  Uint8List? _localPicture(AttachmentView file) {
    final picture = this._attachedHere[file.hash];
    if (picture == null || picture.mediaType != file.mediaType) return null;
    return picture.data;
  }

  Future<Uint8List> attachedPicture(AttachmentView file) =>
      this.thumbnails.load(file);

  /// Only a pending upload still reads from the picker.
  Future<Uint8List> composerPicture(ComposerFile file) => switch (file) {
    ComposerFile(:final read?) => checkedPicture(file.mediaType, read),
    ComposerFile(state: AttachedFile(:final attachment)) =>
      this.attachedPicture(attachment),
    _ => throw StateError("${file.name} can't be read"),
  };

  /// Saves `data`, the picture `name`, as [exportChat] saves a chat.
  Future<void> savePicture(String name, Uint8List data) async {
    try {
      await saveFile(this._saver, name, data);
    } on Exception catch (e) {
      final message = "The picture couldn't be saved. Reason: ${_reason(e)}";
      final error = ErrorView(kind: ErrorKind.other, message: message);
      if (!this.isClosed) this._errors.add(error);
    }
  }

  /// The client's calls on homes' files. Only a store over a client can.
  FileCalls get fileCalls => this._fileCalls!;

  /// Opens the client's view of a chat's tab. Only a store over a client
  /// can.
  OpenLiveView get liveView => this._liveView!;

  /// Opens the client's view of a home's desktop. Only a store over a
  /// client can.
  OpenDesktopView get desktopView => this._desktopView!;

  /// The uploads and downloads of homes' files, which go on as the Files
  /// page closes. Only a store over a client has any.
  Transfers get transfers =>
      this._transfers ??= Transfers(this.fileCalls, this._saver);
  Transfers? _transfers;

  /// Whether [close] let the client go.
  bool isClosed = false;

  /// Stops following the client, lets it go, and disposes the views.
  void close() {
    assert(!this.isClosed);
    this.isClosed = true;
    for (final close in this._closers) {
      close();
    }
    this._onClose?.call();

    for (final view in <ChangeNotifier>[
      this.session,
      this.chats,
      this.chat,
      this.blocks,
      this.homes,
      this.credits,
      this.models,
      this.settings,
      this.routines,
      this.bots,
      this.search,
      this.newChatModel,
      this.newChatEffort,
      this.jump,
      ...this._files.values,
      ?this._transfers,
    ]) {
      view.dispose();
    }
    this._files.clear();
    this._clearPictures(endSession: true);
    unawaited(this._composer.close());
    unawaited(this._errors.close());
    unawaited(this._passwordChanged.close());
  }

  /// Applies each batch that `nextUpdates` returns, in order, until it
  /// returns none or the store closes. A batch that arrives once it has
  /// closed changes nothing. A failed call, as when Rust panics, ends the
  /// pulling, so the session fails with its error rather than the views
  /// stopping without a word.
  Future<void> _pull(Future<List<Update>> Function() nextUpdates) async {
    while (!this.isClosed) {
      final List<Update> batch;
      try {
        batch = await nextUpdates();
      } catch (error, stack) {
        FlutterError.reportError(
          FlutterErrorDetails(
            exception: error,
            stack: stack,
            library: "the store",
            context: ErrorDescription("while taking the client's updates"),
          ),
        );
        if (this.isClosed) return;
        final view = ErrorView(kind: ErrorKind.other, message: "$error");
        this.apply(
          SessionUpdate(
            session: FailedSessionView(error: view, unreadable: false),
          ),
        );
        return;
      }
      if (this.isClosed || batch.isEmpty) return;
      batch.forEach(this.apply);
    }
  }

  /// Applies `update` to the views.
  void apply(Update update) {
    final first = this._firstRequest;
    this._firstRequest = null;
    switch (update) {
      case SessionUpdate(:final session):
        this._forgetAccountGone(session);
        this.session.value = session;
      case ChatsUpdate(:final chats):
        if (this.chats.value.isEmpty &&
            chats.length == 1 &&
            !chats.single.held &&
            !chats.single.incognito &&
            this.selectedHome?.newChat is OpeningNewChatView) {
          this._firstRequest = chats.single.id;
        }
        this._forgetDropped(chats);
        this.chats.value = chats;
      case ChatUpdate(:final chat):
        if (chat != null && !chat.held && chat.id == first) {
          this._clearPicks();
        }
        // Another chat's blocks are gone; all of the new one's follow.
        if (chat?.id != this.chat.value?.id) {
          this.newChatEffort.value = null;
          this._leavePictures();
          this.blocks.clear();
        }
        // The client drops a switch asked for while the chat's turn is open.
        if (chat != null &&
            chat.run != RunView.idle &&
            this._switched?.chat == chat.id) {
          this._switched = null;
        }
        this.chat.value = chat;
      case BlocksUpdate(:final chat):
        this.blocks.apply(update);
        // Once the version the user switched to shows, the list goes to the
        // message it hangs from.
        if (this._switched case (chat: final at, :final node) when at == chat) {
          if (this.blocks.versionPlace(node) case final key?) {
            this._switched = null;
            this.jump.value = (chat: chat, key: key, mark: false);
          }
        }
      case HomesUpdate(:final homes):
        this._updateHomes(homes);
      case CreditsUpdate(:final credits):
        this.credits.value = credits;
      case CreditHistoryUpdate(:final history):
        this.creditHistory.value = history;
      case ModelsUpdate(:final models):
        this.models.value = models;
      case SettingsUpdate(:final settings):
        this.settings.value = settings;
      case RoutinesUpdate(:final routines):
        this.routines.value = routines;
      case BotsUpdate(:final bots):
        this.bots.value = bots;
      case SearchUpdate(:final search):
        this.search.value = search;
      case PasswordChangedUpdate():
        this._passwordChanged.add(update);
      case ComposerUpdate(:final chat, :final text, :final attachments):
        this._fillComposer(chat, text, attachments);
      case UnsentUpdate(:final chat, :final text, :final attachments):
        // Never over what the user has written or attached since.
        final draft = chat ?? "";
        final empty =
            (this.drafts[draft]?.isEmpty ?? true) &&
            this._filesOf(draft).value.isEmpty;
        if (empty) this._fillComposer(draft, text, attachments);
      // Only these two kinds can refuse a connect before Starting.
      // Other also covers some background errors the client doesn't tag.
      case ErrorUpdate(:final error)
          when this._awaitingConnect.isNotEmpty &&
              (error.kind == ErrorKind.serverAddress ||
                  error.kind == ErrorKind.other):
        final (:home, :opening) = this._awaitingConnect.removeAt(0);
        // The opening uses notices. An untagged error doesn't revoke
        // approval to open its matching mail flow.
        if (!opening &&
            !this._awaitingConnect.any((entry) => entry.home == home)) {
          this._signIns[home]?.pending = null;
        }
        final refusal = this._awaitingConnect.isEmpty ? this._refusal : null;
        if (refusal != null) this._refusal = null;
        (refusal ?? this._tell)(error);
      case ErrorUpdate(:final error):
        this._tell(error);
    }
    this._liveUpdates = this._live ? this._liveUpdates + 1 : 0;
    if (this._listComplete) this._forgetUnlisted();
  }

  /// Calls `forget` each time the store forgets chats, for what keeps
  /// something of them: with those deleted, or null once the account is gone
  /// and every chat with it. Gives what stops it.
  VoidCallback onForget(ValueChanged<Set<String>?> forget) {
    this._forgetters.add(forget);
    return () => this._forgetters.remove(forget);
  }

  /// The drafts for a restart into an update to carry, with the account
  /// whose they are: none once signed out. While the list of chats is
  /// complete, only a new chat's and those of the chats listed.
  CarriedDrafts? get draftsToCarry {
    final account = this._account;
    if (account == null) return null;
    final complete = this._listComplete;
    final listed = {for (final chat in this.chats.value) chat.id};
    return (
      account: account,
      drafts: {
        for (final MapEntry(:key, :value) in this.drafts.entries)
          if (!complete || key.isEmpty || listed.contains(key)) key: value,
      },
    );
  }

  /// Forgets what the store keeps of each chat that `chats` drops from the
  /// list: one deleted, here or on another device, or asked for and never
  /// made. While the account isn't open the client lists no chats, which
  /// deletes none.
  void _forgetDropped(List<ChatSummary> chats) {
    if (this.session.value is! ReadySessionView) return;
    final listed = {for (final chat in chats) chat.id};
    final dropped = [
      for (final chat in this.chats.value)
        if (!listed.contains(chat.id)) chat.id,
    ];
    if (dropped.contains(this.chat.value?.id)) {
      // The gallery can uncover the deleted chat before ChatUpdate arrives.
      // Remove its rows now so they cannot request their pictures again.
      this._leavePictures();
      this.blocks.clear();
    }
    if (dropped.isNotEmpty) this._forget(dropped);
  }

  /// Forgets each carried draft of a chat that the complete list lacks, but
  /// a new chat's, once: one deleted while the app was closed, which the
  /// list never showed in this run for [_forgetDropped] to find.
  void _forgetUnlisted() {
    final carried = this._carried;
    if (carried == null) return;
    this._carried = null;
    final listed = {for (final chat in this.chats.value) chat.id};
    final unlisted = [
      for (final key in carried)
        if (key.isNotEmpty &&
            !listed.contains(key) &&
            this.drafts.containsKey(key))
          key,
    ];
    if (unlisted.isNotEmpty) this._forget(unlisted);
  }

  /// Whether the list of chats has every chat of the account. A first sync,
  /// a rebuilt replica's too, lists only the chats made here until it is
  /// live. The client sends a session's change before the list's, so the
  /// list is complete once an update after the session went live is applied,
  /// the session still live.
  bool get _listComplete => this._liveUpdates > 1;

  /// Whether the session is ready and its sync live.
  bool get _live => switch (this.session.value) {
    ReadySessionView(:final account) => account.sync_.state is LiveSyncState,
    _ => false,
  };

  /// Forgets what the store keeps of every chat, a new chat's draft too, once
  /// the account's session on this device ends, as `session` tells:
  /// - at a sign-out, which the account's deletion or reset ends in too;
  /// - at a new account's recovery code, as a reset from a mailed link
  ///   makes one in place of the open account, under its number or not;
  /// - or once the session names another account, as one that another
  ///   client on the device signed in to before this one took it back.
  ///
  /// A lock keeps it all but the incognito chats, which it ends.
  void _forgetAccountGone(SessionView session) {
    final kept = this._account;
    this._account = switch (session) {
      SignedOutSessionView() => null,
      ReadySessionView(:final account) => account.number,
      LockedSessionView(:final account) ||
      RecoveryCodeSessionView(:final account) => account,
      _ => kept,
    };
    final gone = switch (session) {
      SignedOutSessionView() || RecoveryCodeSessionView() => true,
      _ => kept != null && this._account != kept,
    };
    // The session arrives before its homes. Only a fresh snapshot while
    // ready can enable connection controls, even after unlocking.
    if (gone || session is! ReadySessionView) {
      this._signIns.clear();
      this._awaitingConnect.clear();
      this._refusal = null;
    }
    if (gone || session is! ReadySessionView) this._forgetIncognito();
    if (gone) {
      this._dismissedShares.clear();
      this.homes.value = const [];
      this._clearPicks();
      this._forget({
        ...this.drafts.keys,
        ...this._files.keys,
      }, endSession: true);
    }
  }

  /// Forgets the incognito chats, and what was drawn of them, without
  /// waiting for the client to say they are gone.
  void _forgetIncognito() {
    final ended = {
      for (final chat in this.chats.value)
        if (chat.incognito) chat.id,
    };
    if (this.chat.value case ChatView(:final id, incognito: _?)) {
      ended.add(id);
      this._leavePictures();
      this.blocks.clear();
      this.chat.value = null;
    }
    if (ended.isEmpty) return;
    this.chats.value = [
      for (final chat in this.chats.value)
        if (!chat.incognito) chat,
    ];
    this._forget(ended);
  }

  /// Forgets the drafts under `keys` and their files, and the pictures kept,
  /// which may be theirs.
  void _forget(Iterable<String> keys, {bool endSession = false}) {
    for (final key in keys) {
      this.drafts.remove(key);
      // Its composer may still listen, and an upload under way finds its
      // file gone.
      this._files[key]?.value = const [];
    }
    this._clearPictures(endSession: endSession);
    for (final forget in this._forgetters) {
      forget(endSession ? null : keys.toSet());
    }
  }

  void _clearPictures({required bool endSession}) {
    this._pictures.clear();
    this._attachedHere.clear();
    if (endSession) {
      this._leavePictures();
      this._thumbnails?.close();
      this._thumbnails = null;
    } else {
      this._thumbnails?.clear();
    }
  }

  /// Makes `text` and `attachments` the draft under `draft`, and tells its
  /// composer.
  void _fillComposer(
    String draft,
    String text,
    List<AttachmentView> attachments,
  ) {
    this.drafts[draft] = text;
    this._filesOf(draft).value = [
      for (final attachment in attachments) ComposerFile.attached(attachment),
    ];
    this._composer.add((draft: draft, text: text));
  }

  // The client can replace a flow before Flutter redraws its buttons.
  bool currentFlow(String home, ConnectFlowView flow) =>
      !this.isClosed &&
      this.session.value is ReadySessionView &&
      this._signIns[home]?.dismissed == false &&
      this.home(home)?.connect.flow == flow;

  String? signInLink(String home, ConnectFlowView flow) {
    if (flow.pasted || !this.currentFlow(home, flow)) return null;
    return switch (flow.state) {
      OpenConnectState(:final link, :final expiresAt)
          when expiresAt > DateTime.now().millisecondsSinceEpoch ~/ 1000 =>
        pageLink(link),
      _ => null,
    };
  }

  Future<void> openSignIn(String home, ConnectFlowView flow) async {
    final link = this.signInLink(home, flow);
    if (link == null) return;
    try {
      await openLink(link);
    } catch (_) {
      // A launcher error can include the link. Copy remains available.
    }
  }

  /// A dismissed result stays hidden across visits to Files.
  final Set<String> _dismissedShares = {};

  FileShareView? fileShare(HomeView home) =>
      this._dismissedShares.contains(home.id) ? null : home.fileShare;

  void dismissShare(String home) => this._dismissedShares.add(home);

  void _updateHomes(List<HomeView> homes) {
    this._dismissedShares.removeWhere(
      (id) =>
          this.home(id)?.fileShare !=
          homes.where((home) => home.id == id).firstOrNull?.fileShare,
    );
    if (this.session.value is! ReadySessionView) {
      this.homes.value = homes;
      return;
    }
    final open = <(String, ConnectFlowView, Object)>[];
    this._signIns.removeWhere((id, _) => !homes.any((h) => h.id == id));
    final last = this._awaitingConnect.lastOrNull;
    this._awaitingConnect.removeWhere(
      (entry) => !this._signIns.containsKey(entry.home),
    );
    for (final home in homes) {
      final id = home.id;
      final signIn = this._signIns.putIfAbsent(id, _SignIn.new);
      final flow = home.connect.flow;
      final before = this.home(id)?.connect.flow;
      if (before != flow && !startsAgain(flow)) {
        final index = this._awaitingConnect.indexWhere(
          (entry) => entry.home == id,
        );
        if (index >= 0) this._awaitingConnect.removeAt(index);
        // A newer submission on this home owns the pending launch.
        if (this._awaitingConnect.any((entry) => entry.home == id)) continue;
      }
      if (signIn.update(before, flow) case final opened?) {
        open.add((id, opened, signIn.revision));
      }
    }
    if (last != this._awaitingConnect.lastOrNull) this._refusal = null;
    this.homes.value = homes;
    for (final (id, flow, revision) in open) {
      if (revision == this.flowKey(id)) unawaited(this.openSignIn(id, flow));
    }
  }

  /// The selected home, where a new chat goes.
  HomeView? get selectedHome =>
      this.homes.value.where((home) => home.selected).firstOrNull;

  /// The home `id`, if the client knows it.
  HomeView? home(String id) =>
      this.homes.value.where((home) => home.id == id).firstOrNull;

  ModelOptions get modelOptions =>
      ModelOptions(this.models.value, this.readCredit);

  String? get unlockedDefault => privacy.unlockedDefault(
    this.privacyControls,
    free: this.modelOptions.free,
  );

  /// The client keeps the saved preference while Free runs another model.
  String? get defaultModel {
    final options = this.modelOptions;
    if (options.available case final model?) return model.id;
    final settings = this.settings.value;
    final effective = settings?.newChatModel ?? settings?.model;
    if (options.models.any((m) => m.id == effective)) return effective;
    return options.models.where((m) => m.default_).firstOrNull?.id;
  }

  HomeView? destination(String? chat) {
    if (chat == null) return this.selectedHome;
    final open = this.chat.value;
    return open != null && open.id == chat ? this.home(open.home) : null;
  }

  privacy.SendHold? sendHold(String? chat) {
    final settings = this.settings.value;
    final choice = chat == null
        ? this.firstModel
        : this.chat.value?.recordedModel;
    return privacy.sendHold(
      this.destination(chat),
      settings?.privacy,
      this.models.value,
      choice ?? settings?.model,
    );
  }

  /// The model open chat `chat` runs on, or with none, a new chat's: the one
  /// picked for it, else the default.
  String? modelOf(String? chat) => chat == null
      ? this.firstModel ?? this.defaultModel
      : this.chat.value?.model ?? this.defaultModel;

  /// The reasoning effort of open chat `chat`, or the one it asked its home
  /// for; or with none, a new chat's: the one picked for it, else the
  /// settings'. None is the model's default.
  String? effortOf(String? chat) {
    if (chat != null) {
      final open = this.chat.value;
      final asked = open?.askedEffort;
      return asked == null ? open?.effort : asked.effort;
    }
    final picked = this.newChatEffort.value;
    return picked == null ? this.settings.value?.effort : picked.level;
  }

  /// What the effort's menu waits on, when it can't be opened, for open chat
  /// `chat`, or with none, for a new chat: the account's settings, until
  /// they are read, when it names no effort; then a pick on its way, which
  /// it names: a new chat's to the settings, as any change of them is, and
  /// an open chat's to its home.
  PickWaits? effortWaits(String? chat) {
    final settings = this.settings.value;
    if (settings == null || settings.loading) return PickWaits.unnamed;
    final onItsWay = chat == null
        ? settings.pending
        : this.chat.value?.askedEffort != null;
    return onItsWay ? PickWaits.named : null;
  }

  /// The reasoning efforts to pick from: those that model `id` takes, on a
  /// `home` that sets them.
  List<String> effortsOf(String? id, HomeView? home) {
    if (home?.lacksEffort ?? false) return const [];
    final model = this.models.value.where((model) => model.id == id);
    return model.firstOrNull?.efforts ?? const [];
  }

  /// Whether model `id` sees images. One the client doesn't list doesn't.
  bool seesImages(String? id) =>
      this.models.value.any((model) => model.id == id && model.seesImages);

  /// Model `id`'s name for the user, or the default's for none.
  String modelName(String? id) {
    final model = id ?? this.defaultModel;
    for (final choice in this.models.value) {
      if (choice.id == model) return choice.name;
    }
    return model ?? "Default model";
  }
}

/// A file in a composer, which a message carries once it is attached.
final class ComposerFile {
  const ComposerFile({
    required this.name,
    required this.size,
    required this.mediaType,
    this.state = const UploadingFile(),
    this.read,
  });

  /// A file attached already, as a rewind gives it back.
  ComposerFile.attached(AttachmentView attachment)
    : this(
        name: attachment.name ?? attachment.mediaType,
        size: attachment.size,
        mediaType: attachment.mediaType,
        state: AttachedFile(attachment),
      );

  final String name;

  /// In bytes.
  final int size;
  final String mediaType;
  final FileState state;

  /// Reads a picked file for upload or retry. Released once attached.
  final Future<Uint8List> Function()? read;

  bool get isImage => this.mediaType.startsWith("image/");

  /// Whether "Try again" uploads it again: it failed, and it can be read.
  bool get canRetry => this.state is FailedFile && this.read != null;

  ComposerFile withState(FileState state) => ComposerFile(
    name: this.name,
    size: this.size,
    mediaType: this.mediaType,
    state: state,
    read: state is AttachedFile ? null : this.read,
  );
}

/// Where a composer's file is.
sealed class FileState {
  const FileState();
}

final class UploadingFile extends FileState {
  const UploadingFile();
}

/// Uploaded, as `attachment`, which a send carries.
final class AttachedFile extends FileState {
  const AttachedFile(this.attachment);

  final AttachmentView attachment;
}

/// Its upload failed, for `why`.
final class FailedFile extends FileState {
  const FailedFile(this.why);

  final String why;
}

/// The server a store's client talks to, as the app's flavor picks it.
sealed class Server {
  const Server();

  /// The origin of this server's web app, where people pay when the app
  /// takes no payment.
  String get web;
}

/// The client's fake, with no server, whose mailed code is always
/// `1234-5678`.
final class FakeServer extends Server {
  const FakeServer();

  /// Prod's, as the fake stands in for prod.
  @override
  String get web => "https://app.lexe.bot";
}

/// A dev stack's server, or staging's, at `origin`. Each keeps the last mail
/// to some addresses, or all, for a page to show, and says so of each code.
final class RemoteServer extends Server {
  const RemoteServer(this.origin, {this.staging = false});

  final String origin;

  /// Its own: the backend serves the web app too.
  @override
  String get web => this.origin;

  /// Staging's. Its web page is behind a gate but its API isn't, so it asks
  /// the apps for an invite.
  final bool staging;

  /// The page that shows the last mail kept for `to`.
  String mailPage(String to) =>
      "${this.origin}/fake/mail?to=${Uri.encodeQueryComponent(to)}";
}

/// Whether `block` is a call that can change files and has ended.
bool _changedFiles(Block? block) => switch (block?.content) {
  ToolCallBlockContent(:final name, :final status) =>
    (status == ToolStatus.done || status == ToolStatus.failed) &&
        changesFiles(name),
  _ => false,
};

/// Tells its listeners that something happened: once, soon after, however
/// many times it did meanwhile.
class _Signal extends ChangeNotifier {
  bool _due = false;

  void tell() {
    if (this._due) return;
    this._due = true;
    scheduleMicrotask(() {
      this._due = false;
      this.notifyListeners();
    });
  }
}

/// The open chat's blocks, in order, each in a notifier of its own so that
/// an update redraws only the blocks it names. It notifies its own listeners
/// when the order changes.
class BlockList extends ChangeNotifier {
  List<String> _keys = const [];
  final Map<String, ValueNotifier<Block>> _blocks = {};

  /// Each approval block's key, by the tool call it asks about.
  final Map<String, String> _approvals = {};

  final _Signal _filesChanged = _Signal();

  /// Tells that a call that can change files ended, done or failed, since the
  /// chat's blocks were first held.
  Listenable get filesChanged => this._filesChanged;

  /// Each block's key, oldest first.
  List<String> get keys => this._keys;

  int get length => this._keys.length;

  /// The block `key`, which [keys] lists.
  ValueListenable<Block> operator [](String key) => this._blocks[key]!;

  bool contains(ValueListenable<Block> block) =>
      this._blocks[block.value.key] == block;

  /// Applies a `blocks` update, which replaces the blocks it holds, and the
  /// order if it holds one.
  void apply(BlocksUpdate update) {
    final held = this._keys.isNotEmpty;
    final changed =
        held &&
        update.blocks.any(
          (block) =>
              _changedFiles(block) &&
              !_changedFiles(this._blocks[block.key]?.value),
        );
    for (final block in update.blocks) {
      if (block.content case ApprovalBlockContent(:final call)) {
        this._approvals[call] = block.key;
      }
      final notifier = this._blocks[block.key];
      if (notifier == null) {
        this._blocks[block.key] = ValueNotifier(block);
      } else {
        notifier.value = block;
      }
    }

    if (changed) this._filesChanged.tell();

    final keys = update.keys;
    if (keys == null) return;
    // A removed block's widget may listen until it is rebuilt, so its
    // notifier stays undisposed.
    final kept = keys.toSet();
    this._blocks.removeWhere((key, _) => !kept.contains(key));
    this._approvals.removeWhere((_, key) => !kept.contains(key));
    this._keys = List.unmodifiable(keys);
    this.notifyListeners();
  }

  /// The approval block that asks about tool call `call`, if any.
  ValueListenable<Block>? approvalOf(String call) {
    final key = this._approvals[call];
    return key == null ? null : this._blocks[key];
  }

  /// The message to show at the top of the view once the version that begins
  /// at node `node` shows: the message itself for an edit's version, or the
  /// message above it for an answer's. Null until it shows.
  String? versionPlace(String node) {
    for (final key in this._keys) {
      final shows = switch (this._blocks[key]?.value.content) {
        UserBlockContent(node: final at) ||
        AssistantBlockContent(node: final at) ||
        ReasoningBlockContent(node: final at) ||
        ApprovalBlockContent(call: final at) ||
        ToolCallBlockContent(node: final at) ||
        OfferBlockContent(call: final at) ||
        QuestionBlockContent(call: final at) ||
        HandOverBlockContent(call: final at) ||
        SummaryBlockContent(node: final at) ||
        EffectBlockContent(node: final at) => at == node,
        _ => false,
      };
      if (shows) return this.turnOf(key);
    }
    return null;
  }

  /// The chat's last reply, whose actions always show, unless a message
  /// follows it.
  String? get lastReply {
    for (final key in this._keys.reversed) {
      final content = this._blocks[key]?.value.content;
      if (content is AssistantBlockContent) return key;
      if (content is UserBlockContent || content is PendingSendBlockContent) {
        return null;
      }
    }
    return null;
  }

  /// Whether reply `key` is the last of its turn: no other reply follows it
  /// before the next message.
  bool endsTurn(String key) {
    for (final later in this._keys.skip(this._keys.indexOf(key) + 1)) {
      switch (this._blocks[later]?.value.content) {
        case AssistantBlockContent():
          return false;
        case UserBlockContent() || PendingSendBlockContent():
          return true;
        default:
      }
    }
    return true;
  }

  /// Whether reply `key` is the last of a turn that ended cut off at the
  /// model's limit, whose actions always show too, as they hold its cost.
  bool endsCutTurn(String key) {
    for (final later in this._keys.skip(this._keys.indexOf(key) + 1)) {
      switch (this._blocks[later]?.value.content) {
        case TurnEndBlockContent(outcome: CutTurnOutcome()):
          return true;
        case AssistantBlockContent() ||
            UserBlockContent() ||
            PendingSendBlockContent():
          return false;
        default:
      }
    }
    return false;
  }

  /// The nearest user message at or before block `key`, which starts its
  /// turn.
  String? turnOf(String key) {
    for (var i = this._keys.indexOf(key); i >= 0; i--) {
      final block = this._blocks[this._keys[i]]?.value;
      if (block?.content is UserBlockContent) return block!.key;
    }
    return null;
  }

  /// The descriptions of the effects after block `key`, which can't be
  /// taken back.
  List<String> effectsAfter(String key) => [
    for (final later in this._keys.skip(this._keys.indexOf(key) + 1))
      ...switch (this._blocks[later]?.value.content) {
        EffectBlockContent(:final what) => [what],
        ToolCallBlockContent(:final effects) => effects.map((e) => e.what),
        _ => const <String>[],
      },
  ];

  @override
  void dispose() {
    for (final block in this._blocks.values) {
      block.dispose();
    }
    super.dispose();
  }

  /// Forgets every block, as when another chat opens.
  void clear() {
    if (this._keys.isEmpty && this._blocks.isEmpty) return;
    this._blocks.clear();
    this._approvals.clear();
    this._keys = const [];
    this.notifyListeners();
  }
}
