// A request for a folder's card: the folder, the agent's words, and the
// command that shares it, which Copy writes to the clipboard and nothing
// reads; its buttons answer, and once answered it says how it ended.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AnsweringFolderRequestState,
        AskedFolderRequestState,
        FolderRequestBlockContent,
        FolderRequestState,
        NotNowFolderRequestState,
        NotSharedFolderRequestState,
        RunView,
        SharedFolderRequestState;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart'
    show BlockActions, FolderRequestCard;

import 'fixtures.dart';

const String command = "lexebot folders add ~/'My Docs' --read-only";
const String keys =
    "This folder holds keys or logins, so anyone who reads the folder can act "
    "as you.";

/// The card of a request for `~/My Docs`, to read, in `state`; the intents
/// it sends.
Future<List<rs.Intent>> pumpCard(
  WidgetTester tester, {
  FolderRequestState state = const AskedFolderRequestState(),
  String? warning,
}) async {
  final t = TestStore()..signIn();
  final sent = <rs.Intent>[];
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: FolderRequestCard(
          request: FolderRequestBlockContent(
            call: "n-call",
            path: "~/My Docs",
            change: false,
            why: "To read your notes",
            computer: "Ada's Mac",
            command: command,
            warning: warning,
            state: state,
          ),
          actions: BlockActions(
            dispatch: sent.add,
            send: (_) {},
            goOn: () {},
            picture: t.store.picture,
            attached: t.store.attached,
            report: t.store.reportReply,
            blocks: t.store.blocks,
            models: t.store.models,
            homes: t.store.homes,
            settings: t.store.settings,
            modelName: t.store.modelName,
            chat: "a",
            run: RunView.waitingApproval,
            onEdit: (_) {},
            onCredits: () {},
            onMemory: () {},
            onAbout: () {},
            onFile: (_, {folder = false}) {},
            onBrowser: ({required control}) {},
          ),
        ),
      ),
    ),
  );
  return sent;
}

void main() {
  testWidgets("shows the folder, the agent's words and the command", (
    tester,
  ) async {
    await pumpCard(tester);
    expect(find.text("Share ~/My Docs for the agent to read?"), findsOne);
    expect(find.text("The agent says: “To read your notes”"), findsOne);
    expect(find.text("On Ada's Mac, run:"), findsOne);
    expect(find.text(command), findsOne);
    expect(find.text(keys), findsNothing);
    await pumpCard(tester, warning: keys);
    expect(find.text(keys), findsOne);
  });

  testWidgets("copies the command on a tap, and reads no clipboard", (
    tester,
  ) async {
    final calls = <MethodCall>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        calls.add(call);
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await pumpCard(tester);
    await tester.tap(find.byTooltip("Copy"));
    await tester.pump();
    final clipboard = calls.where((c) => c.method.startsWith("Clipboard."));
    expect(clipboard.map((c) => c.method), ["Clipboard.setData"]);
    expect((clipboard.single.arguments as Map)["text"], command);
  });

  testWidgets("answers with its buttons", (tester) async {
    final sent = await pumpCard(tester);
    await tester.tap(find.text("I've shared the folder"));
    await tester.tap(find.text("Not now"));
    expect(sent, [
      const rs.ApproveIntent(chat: "a", call: "n-call", allow: true),
      const rs.ApproveIntent(chat: "a", call: "n-call", allow: false),
    ]);
  });

  testWidgets("waits for an answer, then says how it ended", (tester) async {
    await pumpCard(
      tester,
      state: const AnsweringFolderRequestState(allow: true),
    );
    expect(find.text("Checking"), findsOne);
    expect(find.text("I've shared the folder"), findsNothing);
    for (final (state, said) in const [
      (SharedFolderRequestState(), "Shared ~/My Docs"),
      (NotSharedFolderRequestState(), "Not shared yet"),
      (NotNowFolderRequestState(), "Not now"),
    ]) {
      await pumpCard(tester, state: state);
      expect(find.text(said), findsOne);
      expect(find.text(command), findsNothing);
    }
  });
}
