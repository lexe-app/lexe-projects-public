// An approval's card says why it asks, where the client says, under the
// question. Until it is answered, it stands in for its call's row.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AnsweredApprovalState,
        AnsweringApprovalState,
        ApprovalBlockContent,
        ApprovalState,
        AskedApprovalState,
        Block,
        BlocksUpdate,
        ChatSummary,
        OpenChatIntent,
        RunView,
        ToolStatus,
        ToolTitle;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show Fonts, LxTheme;
import 'package:lexe_bot/widget/blocks.dart'
    show ApprovalCard, BlockActions, ToolCallCard;

import 'block_list_test.dart' show pumpList;
import 'fake.dart';
import 'fixtures.dart';
import 'stack_test.dart' show call;

/// The client's words for a call that asks because its computer has no
/// sandbox.
const String unsandboxed =
    "Asks first because this computer runs commands outside a sandbox.";

const String command = "curl -o invoice.pdf https://acme.example";

/// The card of an approval of `shell` in `state`, with `why`.
Future<void> pumpCard(
  WidgetTester tester, {
  String? why,
  ApprovalState state = const AskedApprovalState(signed: false),
}) async {
  final t = TestStore()..signIn();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: ApprovalCard(
          approval: ApprovalBlockContent(
            call: "n-call",
            name: "shell",
            title: const ToolTitle(action: "Running", detail: command),
            input: '{"command": "$command"}',
            state: state,
            why: why,
          ),
          actions: BlockActions(
            dispatch: t.store.dispatch,
            send: (_) {},
            picture: t.store.picture,
            report: t.store.reportReply,
            blocks: t.store.blocks,
            models: t.store.models,
            homes: t.store.homes,
            modelName: t.store.modelName,
            chat: "a",
            run: RunView.waitingApproval,
            onEdit: (_) {},
            onCredits: () {},
            onMemory: () {},
            onAbout: () {},
            onFile: (_) {},
            onBrowser: ({required control}) {},
          ),
        ),
      ),
    ),
  );
}

/// The card's lines of text.
Finder texts() =>
    find.descendant(of: find.byType(ApprovalCard), matching: find.byType(Text));

void main() {
  testWidgets("says why under the question, while asked or answered", (
    tester,
  ) async {
    for (final state in const [
      AskedApprovalState(signed: false),
      AnsweringApprovalState(allow: true),
    ]) {
      await pumpCard(tester, why: unsandboxed, state: state);
      final question = find.textContaining("Allow:");
      final why = find.text(unsandboxed);
      expect(why, findsOne);
      final top = tester.getTopLeft(why).dy;
      expect(top, greaterThan(tester.getBottomLeft(question).dy));
      expect(top, lessThan(tester.getTopLeft(find.text("Details")).dy));
    }

    // In a quieter style than the question's.
    final question = tester.widget<Text>(find.textContaining("Allow:"));
    final why = tester.widget<Text>(find.text(unsandboxed));
    expect(why.style!.fontSize, lessThan(question.style!.fontSize!));
    expect(why.style!.fontVariations, [Fonts.weightNormal]);
  });

  testWidgets("asks in its call's words, not by the tool's name", (
    tester,
  ) async {
    await pumpCard(tester);
    final question = "Allow: Running  $command";
    expect(find.text(question, findRichText: true), findsOne);
    expect(find.textContaining("shell"), findsNothing);
  });

  testWidgets("says nothing more where the client gives no why", (
    tester,
  ) async {
    await pumpCard(tester, why: unsandboxed);
    final withWhy = texts().evaluate().length;
    await pumpCard(tester);
    expect(texts(), findsExactly(withWhy - 1));
    expect(find.text(unsandboxed), findsNothing);
  });

  testWidgets("stands in for its call's row until it is answered", (
    tester,
  ) async {
    final waiting = call(
      "c",
      command,
      action: "Running",
      status: ToolStatus.waiting,
    );
    const asked = Block(
      key: "p",
      at: 2,
      content: ApprovalBlockContent(
        call: "n-c",
        name: "shell",
        title: ToolTitle(action: "Running", detail: command),
        input: "{}",
        state: AskedApprovalState(signed: false),
      ),
    );
    final t = await pumpList(
      tester,
      blocks: [userBlock("u", "Get the invoice"), waiting, asked],
      run: RunView.waitingApproval,
    );
    expect(find.byType(ApprovalCard), findsOne);
    expect(find.byType(ToolCallCard), findsNothing);

    t.apply(
      const BlocksUpdate(
        chat: "a",
        blocks: [
          Block(
            key: "p",
            at: 2,
            content: ApprovalBlockContent(
              call: "n-c",
              name: "shell",
              title: ToolTitle(action: "Running", detail: command),
              input: "{}",
              state: AnsweredApprovalState(allow: true),
            ),
          ),
        ],
      ),
    );
    await tester.pump();
    expect(find.byType(ApprovalCard), findsNothing);
    expect(find.byType(ToolCallCard), findsOne);
  });

  test("on the fake, a call outside the sandbox says so", () async {
    final store = startFake("sandbox_off_waiting");
    ChatSummary? notes() => store.chats.value
        .where((chat) => chat.title == "This week's notes")
        .firstOrNull;
    await until(() => notes() != null);
    store.dispatch(OpenChatIntent(chat: notes()!.id));
    ApprovalBlockContent? asked() => [
      for (final key in store.blocks.keys)
        if (store.blocks[key].value.content case final ApprovalBlockContent a
            when a.state is AskedApprovalState)
          a,
    ].firstOrNull;
    await until(() => asked() != null);
    expect(asked()!.name, "shell");
    expect(asked()!.why, unsandboxed);
  });
}
