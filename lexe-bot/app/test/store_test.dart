import 'dart:async' show Completer, StreamIterator;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AddressConnectTarget,
        AnsweredApprovalState,
        ApprovalBlockContent,
        ApprovalMode,
        AssistantBlockContent,
        Block,
        BlocksUpdate,
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        CheckingDepositView,
        ComposerUpdate,
        ConnectConnectorIntent,
        CronScheduleView,
        EffectBlockContent,
        EffectView,
        ErrorKind,
        ErrorUpdate,
        ErrorView,
        FailedSessionView,
        FreshRoutineChatView,
        ModelView,
        ModelsUpdate,
        OpenChatIntent,
        PasswordChangedUpdate,
        PrivacyLevelView,
        ReadySessionView,
        RoutineView,
        RoutinesUpdate,
        SessionUpdate,
        SettingsUpdate,
        SettingsView,
        StartingSessionView,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle,
        Update,
        UserBlockContent;
import 'package:flutter/foundation.dart' show FlutterError, FlutterErrorDetails;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/store.dart' show BlockList, ClientStore;

import 'fixtures.dart';

void main() {
  group("BlockList", () {
    test("adds blocks in the order of their keys", () {
      final blocks = BlockList();
      var orders = 0;
      blocks.addListener(() => orders++);

      blocks.apply(
        BlocksUpdate(
          chat: "a",
          keys: const ["2", "1"],
          blocks: [userBlock("1", "Hi"), replyBlock("2", "Hello")],
        ),
      );
      expect(blocks.keys, ["2", "1"]);
      expect(blocks["1"].value, userBlock("1", "Hi"));
      expect(orders, 1);
    });

    test("replaces a changed block without reordering", () {
      final blocks = BlockList()
        ..apply(
          BlocksUpdate(
            chat: "a",
            keys: const ["1", "2"],
            blocks: [
              userBlock("1", "Hi"),
              replyBlock("2", "He", streaming: true),
            ],
          ),
        );
      var orders = 0;
      blocks.addListener(() => orders++);
      final reply = blocks["2"];
      final user = blocks["1"];
      var replies = 0;
      var users = 0;
      reply.addListener(() => replies++);
      user.addListener(() => users++);

      // A streamed delta: the block whole, and no keys.
      blocks.apply(
        BlocksUpdate(
          chat: "a",
          blocks: [replyBlock("2", "Hello", streaming: true)],
        ),
      );
      expect(identical(blocks["2"], reply), isTrue);
      expect(reply.value, replyBlock("2", "Hello", streaming: true));
      expect((replies, users, orders), (1, 0, 0));
    });

    test("removes the blocks whose keys are missing", () {
      final blocks = BlockList()
        ..apply(
          BlocksUpdate(
            chat: "a",
            keys: const ["1", "2", "3"],
            blocks: [
              userBlock("1", "Hi"),
              replyBlock("2", "Hello"),
              userBlock("3", "Again"),
            ],
          ),
        );

      // A rewind: the last message is gone.
      blocks.apply(const BlocksUpdate(chat: "a", keys: ["1", "2"], blocks: []));
      expect(blocks.keys, ["1", "2"]);
      expect(blocks.length, 2);
      expect(blocks["2"].value, replyBlock("2", "Hello"));
    });
  });

  test("finds a call's approval, a block's turn, and the effects after", () {
    final blocks = BlockList()
      ..apply(
        const BlocksUpdate(
          chat: "a",
          keys: ["u", "call", "ask", "effect", "reply"],
          blocks: [
            Block(
              key: "u",
              content: UserBlockContent(
                node: "n-u",
                text: "Email it",
                shown: [],
                attachments: [],
                mine: true,
                continues: false,
              ),
            ),
            Block(
              key: "call",
              content: ToolCallBlockContent(
                node: "n-call",
                name: "send_email",
                title: ToolTitle(action: "send_email"),
                input: "{}",
                status: ToolStatus.done,
                output: [],
                effects: [EffectView(what: "Sent a mail", detail: "{}")],
                watch: false,
              ),
            ),
            Block(
              key: "ask",
              content: ApprovalBlockContent(
                call: "n-call",
                name: "send_email",
                title: ToolTitle(action: "send_email"),
                input: "{}",
                state: AnsweredApprovalState(allow: true),
                always: false,
                callsConnector: false,
                showsInput: false,
                alwaysAsks: false,
              ),
            ),
            Block(
              key: "effect",
              content: EffectBlockContent(
                node: "n-effect",
                what: "Sent an email",
                detail: "{}",
              ),
            ),
            Block(
              key: "reply",
              content: AssistantBlockContent(
                node: "n-reply",
                markdown: [],
                streaming: false,
                model: "",
              ),
            ),
          ],
        ),
      );
    expect(blocks.approvalOf("n-call")?.value.key, "ask");
    expect(blocks.approvalOf("n-other"), isNull);
    expect(blocks.turnOf("reply"), "u");
    expect(blocks.effectsAfter("u"), ["Sent a mail", "Sent an email"]);
    expect(blocks.effectsAfter("effect"), isEmpty);
  });

  group("ClientStore", () {
    test("keeps the last value of each view", () {
      final t = TestStore()..signIn();
      final store = t.store;
      expect(store.session.value, isA<ReadySessionView>());
      expect(store.chats.value.single.title, "Look at my notes");
      expect(store.selectedHome?.name, "Cloud");
      expect(store.home("laptop")?.name, "Work laptop");
      expect(store.credits.value?.balanceMicro, 12340000);
    });

    test("forgets the old chat's blocks when another opens", () {
      final t = TestStore()..signIn();
      t.openChat([userBlock("1", "Hi")]);
      expect(t.store.blocks.keys, ["1"]);

      t.apply(ChatUpdate(chat: chatView.copyWithId("b")));
      expect(t.store.blocks.keys, isEmpty);
    });

    test(
      "keeps models, settings and routines; streams password changes",
      () async {
        final t = TestStore();
        final changed = t.store.passwordChanged.first;
        t.apply(
          const ModelsUpdate(
            models: [
              ModelView(
                id: "glm-5-3",
                name: "GLM 5.3",
                default_: true,
                relativeCost: null,
                seesImages: false,
                level: PrivacyLevelView.tee,
              ),
              ModelView(
                id: "kimi-k3",
                name: "Kimi K3",
                default_: false,
                relativeCost: null,
                seesImages: false,
                level: PrivacyLevelView.tee,
              ),
            ],
          ),
        );
        expect(t.store.defaultModel, "glm-5-3");
        expect(t.store.modelName(null), "GLM 5.3");
        expect(t.store.modelName("kimi-k3"), "Kimi K3");

        t.apply(
          const SettingsUpdate(
            settings: SettingsView(
              model: "kimi-k3",
              modelFixed: false,
              newChatModel: "kimi-k3",
              mode: ApprovalMode.ask,
              send: sendAsk,
              memory: true,
              about: aboutNothing,
              deposit: CheckingDepositView(),
              earlierDeposits: [],
              verification: unverified,
              version: "lexe.bot 0.1.2",
            ),
          ),
        );
        expect(t.store.defaultModel, "kimi-k3");

        t.apply(
          const RoutinesUpdate(
            routines: [
              RoutineView(
                id: "r",
                home: "cloud",
                schedule: CronScheduleView(expr: "0 8 * * *", tz: "UTC"),
                prompt: "Summarize my notes",
                posts: FreshRoutineChatView(),
                chatDeleted: false,
                enabled: true,
                done: false,
                auto: false,
                pending: true,
                running: false,
                waitsForDevice: false,
              ),
            ],
          ),
        );
        expect(t.store.routines.value.single.pending, isTrue);

        t.apply(const PasswordChangedUpdate());
        expect((await changed).error, isNull);
      },
    );

    test("streams composer texts and errors", () async {
      final t = TestStore();
      final composer = t.store.composer.first;
      final error = t.store.errors.first;
      t.apply(const ComposerUpdate(chat: "a", text: "Draft", attachments: []));
      t.apply(
        const ErrorUpdate(
          error: ErrorView(kind: ErrorKind.network, message: "Offline"),
        ),
      );
      expect((await composer).text, "Draft");
      expect((await error).message, "Offline");
    });

    test("streams no error that is taken first", () async {
      final t = TestStore();
      final told = <String>[];
      final listening = t.store.errors.listen((e) => told.add(e.message));
      addTearDown(listening.cancel);
      Future<void> fails(String message) {
        final error = ErrorView(kind: ErrorKind.other, message: message);
        t.apply(ErrorUpdate(error: error));
        return pumpEventQueue();
      }

      final offered = <String>[];
      var takes = false;
      final stop = t.store.takeErrors((error) {
        offered.add(error.message);
        return takes;
      });
      await fails("Left");
      expect(offered, ["Left"]);
      expect(told, ["Left"]);
      takes = true;
      await fails("Taken");
      expect(offered, ["Left", "Taken"]);
      expect(told, ["Left"]);

      stop();
      await fails("After");
      expect(offered, ["Left", "Taken"]);
      expect(told, ["Left", "After"]);
    });

    test("gives a step only the error of the connect it sent", () async {
      final t = TestStore()..signIn();
      final refused = <ErrorView>[];
      const connect = ConnectConnectorIntent(
        home: "cloud",
        target: AddressConnectTarget(url: "https://user@tasks.invalid/mcp"),
      );
      const invalid = ErrorView(
        kind: ErrorKind.serverAddress,
        message: "Invalid address",
      );

      // Another intent has closed the step, so its refusal is a notice.
      final error = t.store.errors.first;
      t.store.connect(connect, refused.add);
      t.store.dispatch(const OpenChatIntent(chat: "a"));
      t.apply(const ErrorUpdate(error: invalid));
      expect(refused, isEmpty);
      expect(await error, invalid);

      t.store.connect(connect, refused.add);
      const offline = ErrorView(kind: ErrorKind.network, message: "Offline");
      final notice = t.store.errors.first;
      t.apply(const ErrorUpdate(error: offline));
      expect(refused, isEmpty);
      expect(await notice, offline);
      t.apply(const ErrorUpdate(error: invalid));
      expect(refused, [invalid]);
    });

    test("one whose client couldn't start is failed", () async {
      const error = ErrorView(kind: ErrorKind.other, message: "No disk");
      final store = ClientStore.failed(error);
      await pumpEventQueue();
      expect(
        store.session.value,
        const FailedSessionView(error: error, unreadable: false),
      );
    });

    test("applies the client's batches in order", () async {
      final batches = StreamIterator(
        Stream.fromIterable([
          [
            ChatsUpdate(chats: [chatSummary("a", "First")]),
            ChatsUpdate(chats: [chatSummary("a", "Second")]),
          ],
          const [SessionUpdate(session: StartingSessionView())],
        ]),
      );
      final store = ClientStore(
        dispatch: (_) {},
        nextUpdates: () async =>
            await batches.moveNext() ? batches.current : const [],
      );
      await pumpEventQueue();
      expect(store.chats.value.single.title, "Second");
      expect(store.session.value, const StartingSessionView());
    });

    test(
      "fails the session, and reports it, if a call for updates fails",
      () async {
        final reported = <FlutterErrorDetails>[];
        final onError = FlutterError.onError;
        FlutterError.onError = reported.add;
        addTearDown(() => FlutterError.onError = onError);

        var calls = 0;
        final store = ClientStore(
          dispatch: (_) {},
          nextUpdates: () async {
            calls++;
            throw StateError("Rust panicked");
          },
        );
        addTearDown(store.close);
        await pumpEventQueue();

        expect(
          store.session.value,
          isA<FailedSessionView>().having(
            (session) => session.error.message,
            "message",
            contains("Rust panicked"),
          ),
        );
        expect(reported.single.exception, isA<StateError>());
        // The store stops pulling.
        expect(calls, 1);
      },
    );

    test("lets its client go and applies nothing more once closed", () async {
      final batch = Completer<List<Update>>();
      var closed = 0;
      final store = ClientStore(
        dispatch: (_) {},
        nextUpdates: () => batch.future,
        onClose: () => closed++,
      );
      store.close();
      expect(closed, 1);
      expect(store.isClosed, isTrue);
      // Applying a batch to the disposed views would throw, so one that
      // arrives once the store has closed must change nothing.
      batch.complete(const [SessionUpdate(session: StartingSessionView())]);
      await pumpEventQueue();
      expect(store.session.value, isNull);
      // Its views are disposed: nothing may listen to them anymore.
      expect(() => store.session.addListener(() {}), throwsFlutterError);
      expect(() => store.blocks.addListener(() {}), throwsFlutterError);
    });
  });
}

extension on ChatView {
  ChatView copyWithId(String id) => ChatView(
    id: id,
    home: this.home,
    title: this.title,
    run: this.run,
    modelQuiet: this.modelQuiet,
    pending: this.pending,
    held: this.held,
    browser: this.browser,
  );
}
