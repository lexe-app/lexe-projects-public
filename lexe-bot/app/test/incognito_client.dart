// The client's part in an incognito chat, for tests of the app's screens: it
// holds the chats and answers their intents as the client does.

import 'dart:async' show scheduleMicrotask;

import 'package:app_rs_dart/ffi/app_rs.dart' show FailedCallException;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ApprovalBlockContent,
        ApproveIntent,
        AskedApprovalState,
        AttachmentView,
        Block,
        BlocksUpdate,
        ChatSummary,
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        ChooseModelIntent,
        ClosedLiveViewEvent,
        ComputerView,
        ConfirmModelView,
        EndIncognitoIntent,
        ErrorKind,
        ErrorUpdate,
        ErrorView,
        HomeKind,
        HomesUpdate,
        IncognitoView,
        Intent,
        LockIntent,
        LockedSessionView,
        OnlineHomeState,
        OpenChatIntent,
        PrivacyLevelView,
        RemoveIncognitoImageIntent,
        RunView,
        SendIncognitoIntent,
        SessionUpdate,
        SetIncognitoDraftIntent,
        SignOutIntent,
        SignedOutSessionView,
        StartIncognitoIntent,
        StopIntent,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle,
        Update,
        UserBlockContent;

import 'fixtures.dart';
import 'live_view_test.dart' show ScriptedView;

/// What the live view says as an incognito chat's run ends.
const browserClosed = "The agent's private browser closed as its run ended.";

/// An incognito chat as the client holds it.
class HeldChat {
  HeldChat(this.id);

  final String id;
  String title = "New chat";
  String text = "";
  List<AttachmentView> images = [];
  RunView run = RunView.idle;
  PrivacyLevelView level = PrivacyLevelView.tee;
  ConfirmModelView? confirm;
  final List<Block> blocks = [];

  /// The turn's calls to its browser, which closes as the turn ends.
  List<Block> browsing = [];

  ChatSummary get summary => ChatSummary(
    id: this.id,
    home: "cloud",
    title: this.title,
    updatedAt: DateTime(2026, 11, 13, 10).millisecondsSinceEpoch,
    run: this.run,
    pending: false,
    held: false,
    unread: false,
    incognito: true,
  );

  ChatView get view => ChatView(
    id: this.id,
    home: "cloud",
    title: this.title,
    run: this.run,
    modelQuiet: false,
    pending: false,
    held: false,
    browser: this.browsing.isNotEmpty,
    level: this.level,
    incognito: IncognitoView(
      text: this.text,
      images: List.of(this.images),
      confirm: this.confirm,
    ),
  );
}

/// Answers a [TestStore]'s intents as the client does, each after the app's
/// present work. Its cloud home offers incognito chats, and "Look at my
/// notes" is a saved chat there.
class IncognitoClient {
  IncognitoClient({bool offered = true}) {
    this.t
      ..signIn()
      ..onDispatch = this._take
      ..answerAttachIncognito = this._attach;
    this.offer(offered);
  }

  late final TestStore t = TestStore(liveView: this._watch);

  final List<HeldChat> held = [];

  /// The live view that the app opened last, which the test tells its frames.
  ScriptedView? view;

  /// The open chat's id.
  String? open;

  /// Why the next message is refused, if it is.
  String? refusal;

  int _started = 0;

  HeldChat get chat => this.held.single;

  void offer(bool offered) => this.t.apply(
    HomesUpdate(
      homes: [
        homeAt(
          HomeKind.cloud,
          PrivacyLevelView.tee,
          incognito: offered,
          state: const OnlineHomeState(computer: ComputerView.ready),
        ),
        homes.last,
      ],
    ),
  );

  void _say(Update update) => scheduleMicrotask(() => this.t.apply(update));

  /// Tells the chats and the open one as they are.
  void tell() {
    this._say(
      ChatsUpdate(
        chats: [
          for (final chat in this.held) chat.summary,
          chatSummary("a", "Look at my notes"),
        ],
      ),
    );
    final open = this._held(this.open);
    this._say(ChatUpdate(chat: this.open == "a" ? chatView : open?.view));
  }

  void _tellBlocks(HeldChat chat) {
    if (chat.id != this.open) return;
    this._say(
      BlocksUpdate(
        chat: chat.id,
        keys: [for (final block in chat.blocks) block.key],
        blocks: List.of(chat.blocks),
      ),
    );
  }

  /// The reply so far to the last message, which ends the turn unless it is
  /// `streaming`.
  void reply(String text, {bool streaming = false}) {
    final chat = this.chat;
    chat.blocks
      ..removeWhere((block) => block.key == "reply-${this._turns}")
      ..add(replyBlock("reply-${this._turns}", text, streaming: streaming));
    chat.run = streaming ? RunView.thinking : RunView.idle;
    if (!streaming) this._closeBrowser(chat);
    this.tell();
    this._tellBlocks(chat);
  }

  /// The turn asks whether it may run `command`.
  void ask(String command) {
    final chat = this.chat..run = RunView.waitingApproval;
    chat.blocks.add(
      Block(
        key: "ask",
        at: 2,
        content: ApprovalBlockContent(
          call: "call",
          name: "shell",
          title: ToolTitle(action: "Run", detail: command),
          input: command,
          callsConnector: false,
          showsInput: false,
          state: const AskedApprovalState(signed: false),
          always: false,
          alwaysAsks: false,
        ),
      ),
    );
    this.tell();
    this._tellBlocks(chat);
  }

  /// The turn opened a page in its private browser and reads it.
  void browse() {
    final chat = this.chat..run = RunView.tool;
    chat.browsing = [
      this._call("browser_open", ToolStatus.done, watch: true),
      this._call("browser_read", ToolStatus.running, watch: true),
    ];
    chat.blocks.addAll(chat.browsing);
    this.tell();
    this._tellBlocks(chat);
  }

  Block _call(String name, ToolStatus status, {required bool watch}) => Block(
    key: "$name-${this._turns}",
    at: 2,
    content: ToolCallBlockContent(
      node: "$name-${this._turns}",
      name: name,
      title: ToolTitle(action: name, detail: "shop.example"),
      input: "{}",
      status: status,
      output: const [],
      effects: const [],
      watch: watch,
    ),
  );

  /// The turn of `chat` ended, and its browser with it.
  void _closeBrowser(HeldChat chat) {
    if (chat.browsing.isEmpty) return;
    chat.blocks
      ..removeWhere(chat.browsing.contains)
      ..addAll([
        this._call("browser_open", ToolStatus.done, watch: false),
        this._call("browser_read", ToolStatus.failed, watch: false),
      ]);
    chat.browsing = [];
    this.view?.tell(const ClosedLiveViewEvent(why: browserClosed));
  }

  ScriptedView _watch(String id, int maxWidth) {
    if (this._held(id)?.browsing.isEmpty ?? true) {
      throw const FailedCallException(
        error: ErrorView(
          kind: ErrorKind.other,
          message: "The agent's private browser isn't open.",
        ),
      );
    }
    return this.view = ScriptedView();
  }

  /// The home refuses the message sent before it answers, for `why`: the
  /// message is back in the draft.
  void giveBack(String why) {
    final chat = this.chat..run = RunView.idle;
    final sent = chat.blocks.removeLast().content as UserBlockContent;
    chat
      ..text = [sent.text, if (chat.text.isNotEmpty) chat.text].join("\n\n")
      ..images = [...sent.attachments, ...chat.images];
    this.tell();
    this._tellBlocks(chat);
    this._error(why);
  }

  int _turns = 0;

  HeldChat? _held(String? id) =>
      this.held.where((chat) => chat.id == id).firstOrNull;

  void _error(String message) => this._say(
    ErrorUpdate(
      error: ErrorView(kind: ErrorKind.other, message: message),
    ),
  );

  Future<void> _attach(
    String id,
    String name,
    String mediaType,
    List<int> data,
  ) async {
    final chat = this._held(id)!;
    if (chat.images.length == 10) {
      throw const FailedCallException(
        error: ErrorView(
          kind: ErrorKind.other,
          message: "A message can have at most 10 files.",
        ),
      );
    }
    chat.images.add(
      AttachmentView(
        hash: "hash-$name",
        name: name,
        mediaType: mediaType,
        size: data.length,
      ),
    );
    this.tell();
  }

  void _take(Intent intent) {
    switch (intent) {
      case StartIncognitoIntent():
        final chat = HeldChat("incognito-${++this._started}");
        this.held.add(chat);
        this.open = chat.id;
      case OpenChatIntent(:final chat):
        this.open = chat;
        if (this._held(chat) case final held?) {
          this.tell();
          return this._tellBlocks(held);
        }
      case EndIncognitoIntent(:final chat):
        if (this._held(chat) case final held?) this._closeBrowser(held);
        this.held.removeWhere((held) => held.id == chat);
        if (this.open == chat) this.open = null;
      case SetIncognitoDraftIntent(:final chat, :final text):
        this._held(chat)?.text = text;
      case RemoveIncognitoImageIntent(:final chat, :final image):
        this._held(chat)?.images.removeWhere((held) => held.hash == image);
      case ChooseModelIntent(:final chat):
        this._held(chat)
          ?..confirm = null
          ..level = PrivacyLevelView.unchecked;
      case SendIncognitoIntent(:final chat):
        return this._send(this._held(chat)!);
      case StopIntent(:final chat):
        final stopped = this._held(chat)!..run = RunView.idle;
        this._closeBrowser(stopped);
        this._tellBlocks(stopped);
      case ApproveIntent(:final chat):
        this._held(chat)?.run = RunView.tool;
      case LockIntent() || SignOutIntent():
        this.held.forEach(this._closeBrowser);
        this.held.clear();
        this.open = null;
        return this._say(
          SessionUpdate(
            session: intent is LockIntent
                ? const LockedSessionView(account: "1234 5678 9012 3456")
                : const SignedOutSessionView(signUpUnfinished: false),
          ),
        );
      default:
        return;
    }
    this.tell();
  }

  void _send(HeldChat chat) {
    if (this.refusal case final why?) return this._error(why);
    this._turns += 1;
    final text = chat.text;
    chat.blocks.add(
      Block(
        key: "sent-${this._turns}",
        at: 1,
        content: UserBlockContent(
          node: "node-${this._turns}",
          text: text,
          shown: const [],
          attachments: List.of(chat.images),
          mine: true,
          continues: false,
        ),
      ),
    );
    chat
      ..title = text.isEmpty ? chat.title : text
      ..text = ""
      ..images = []
      ..run = RunView.thinking;
    this.tell();
    this._tellBlocks(chat);
  }
}
