// An approval's card says why it asks, where the client says, and what the
// call will do, where its tool says, under the question. Until it is
// answered, it stands in for its call's row.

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
import 'package:lexe_bot/store.dart' show ClientStore;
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
    "This computer runs commands outside a sandbox, so the agent asks first.";

const String command = "curl -o invoice.pdf https://acme.example";

/// What a move of an event will do, as its tool says.
const List<String> moves = [
  "“Project sync”, Fri, Dec 18, 2026, 3:00 PM",
  "Moves the event to Mon, Dec 21, 2026, 3:00 – 3:30 PM; Invites "
      "dee@example.com",
  "Emails the 3 guests: amy@example.com, bo@example.com, dee@example.com",
];

/// The card of an approval of `shell` in `state`, with `why`, saying what the
/// call will do in the lines of `preview`.
Future<void> pumpCard(
  WidgetTester tester, {
  String? why,
  List<String> preview = const [],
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
            preview: preview,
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

/// The card's paddings.
Finder paddings() => find.descendant(
  of: find.byType(ApprovalCard),
  matching: find.byType(Padding),
);

/// The approval that `store`'s open chat asks, if any.
ApprovalBlockContent? asked(ClientStore store) => [
  for (final key in store.blocks.keys)
    if (store.blocks[key].value.content case final ApprovalBlockContent a
        when a.state is AskedApprovalState)
      a,
].firstOrNull;

/// Opens `store`'s chat titled `title`, once it shows.
Future<void> openChat(ClientStore store, String title) async {
  ChatSummary? chat() =>
      store.chats.value.where((chat) => chat.title == title).firstOrNull;
  await until(() => chat() != null);
  store.dispatch(OpenChatIntent(chat: chat()!.id));
}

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

  testWidgets("says what the call will do, a line each, under why", (
    tester,
  ) async {
    for (final state in const [
      AskedApprovalState(signed: false),
      AnsweringApprovalState(allow: true),
    ]) {
      await pumpCard(tester, why: unsandboxed, preview: moves, state: state);
      var above = tester.getBottomLeft(find.text(unsandboxed)).dy;
      for (final line in moves) {
        final shown = find.text(line);
        expect(shown, findsOne);
        expect(tester.getTopLeft(shown).dy, greaterThanOrEqualTo(above));
        above = tester.getBottomLeft(shown).dy;
      }
      expect(above, lessThan(tester.getTopLeft(find.text("Details")).dy));
    }

    // Past the icon, as the question is, in the card's text style.
    final question = find.textContaining("Allow:");
    final first = find.text(moves.first);
    expect(tester.getTopLeft(first).dx, tester.getTopLeft(question).dx);
    final why = tester.widget<Text>(find.text(unsandboxed));
    expect(tester.widget<Text>(first).style!.fontSize, why.style!.fontSize);

    // A long line wraps, and none is cut.
    final long = find.text(moves[1]);
    expect(
      tester.getSize(long).height,
      greaterThan(tester.getSize(first).height),
    );
    expect(tester.widget<Text>(long).maxLines, isNull);

    // A line starts more than a row's height under the last row of the line
    // above it, and a wrapped row exactly a row's height under its own: so a
    // wrapped row doesn't read as a line. The first line is one row.
    final row = tester.getSize(first).height;
    for (var i = 1; i < moves.length; i++) {
      final lastRow = tester.getBottomLeft(find.text(moves[i - 1])).dy - row;
      final top = tester.getTopLeft(find.text(moves[i])).dy;
      expect(top - lastRow, greaterThan(row));
    }
  });

  testWidgets("says nothing more where its tool says nothing more", (
    tester,
  ) async {
    await pumpCard(tester, why: unsandboxed, preview: moves);
    final withLines = texts().evaluate().length;
    final withPadding = paddings().evaluate().length;
    await pumpCard(tester, why: unsandboxed);
    expect(texts(), findsExactly(withLines - moves.length));
    expect(paddings(), findsExactly(withPadding - 1));
  });

  testWidgets("shows each line as the text it is", (tester) async {
    const said = ["<b>Sync</b> &amp;", "[Sync](https://evil.example) *now*"];
    await pumpCard(tester, preview: said);
    for (final line in said) {
      expect(find.text(line), findsOne);
    }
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
    const ask = Block(
      key: "p",
      at: 2,
      content: ApprovalBlockContent(
        call: "n-c",
        name: "shell",
        title: ToolTitle(action: "Running", detail: command),
        input: "{}",
        preview: moves,
        state: AskedApprovalState(signed: false),
      ),
    );
    final t = await pumpList(
      tester,
      blocks: [userBlock("u", "Get the invoice"), waiting, ask],
      run: RunView.waitingApproval,
    );
    expect(find.byType(ApprovalCard), findsOne);
    expect(find.byType(ToolCallCard), findsNothing);
    expect(find.text(moves.first), findsOne);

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
              preview: moves,
              state: AnsweredApprovalState(allow: true),
            ),
          ),
        ],
      ),
    );
    await tester.pump();
    expect(find.byType(ApprovalCard), findsNothing);
    expect(find.byType(ToolCallCard), findsOne);
    expect(find.text(moves.first), findsNothing);
  });

  test("on the fake, a call outside the sandbox says so", () async {
    final store = startFake("sandbox_off_waiting");
    await openChat(store, "This week's notes");
    await until(() => asked(store) != null);
    expect(asked(store)!.name, "shell");
    expect(asked(store)!.why, unsandboxed);
  });

  test("on the fake, a change of an event says what it does", () async {
    final store = startFake("event_change_waiting");
    await openChat(store, "Project sync");
    await until(() => asked(store) != null);
    expect(asked(store)!.name, "update_event");
    expect(asked(store)!.preview, [
      "“Project sync” · Fri, Dec 18, 2026, 3:00 PM",
      "Note: Emails the 3 guests: amy@example.com, bo@example.com, "
          "dee@example.com",
      "Time: Fri, Dec 18, 2026, 3:00 – 3:30 PM → Mon, Dec 21, 2026, "
          "3:00 – 3:30 PM",
      "Invites: dee@example.com",
    ]);
  });
}
