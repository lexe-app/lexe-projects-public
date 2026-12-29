// A tool call's card says what the call does, as the core titles it, in
// place of the tool's name and arguments, and how far the call is, with how
// long it has run. It starts closed in every status, still showing why it
// failed and its files.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AttachmentView,
        EffectView,
        FileOutputPart,
        OutputPart,
        RunView,
        TextOutputPart,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxIcons, LxPalette, LxTheme;
import 'package:lexe_bot/tool_calls.dart' show failureLine;
import 'package:lexe_bot/widget/blocks.dart'
    show BlockActions, FileChip, ToolCallCard;
import 'package:lexe_bot/widget/components.dart' show waitedLabel;

import 'fixtures.dart';

/// Shows a call of `name` titled `title`, in `status`, which gave back
/// `output`, working since `workingSince` if it works, exited with
/// `exitCode` if it exited non-zero, and did `effects`.
Future<void> pumpCall(
  WidgetTester tester,
  ToolTitle title, [
  ToolStatus status = ToolStatus.done,
  List<OutputPart> output = const [],
  int? workingSince,
  int? exitCode,
  String name = "shell",
  List<EffectView> effects = const [],
]) async {
  final t = TestStore()..signIn();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: Center(
          child: SizedBox(
            width: 360,
            child: ToolCallCard(
              call: ToolCallBlockContent(
                node: "n-call",
                name: name,
                title: title,
                input: '{"command": "ls ~/notes"}',
                status: status,
                exitCode: exitCode,
                workingSince: workingSince,
                output: output,
                effects: effects,
                watch: false,
              ),
              actions: BlockActions(
                dispatch: t.store.dispatch,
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
                run: RunView.idle,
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
      ),
    ),
  );
}

void main() {
  testWidgets("the card says what the call did, on one line", (tester) async {
    await pumpCall(
      tester,
      const ToolTitle(action: "Ran", detail: "ls ~/notes"),
    );
    final title = tester.widget<Text>(find.textContaining("Ran"));
    expect(title.textSpan?.toPlainText(), "Ran  ls ~/notes");
    expect((title.maxLines, title.overflow), (1, TextOverflow.ellipsis));
    expect(find.textContaining("shell"), findsNothing);
  });

  testWidgets("a call that waits says so", (tester) async {
    const title = ToolTitle(action: "Sending a mail");
    await pumpCall(tester, title, ToolStatus.waiting);
    expect(find.text("Sending a mail"), findsOne);
    expect(find.text("Waiting for you"), findsOne);
  });

  testWidgets("a call shows its kind, and only a wait stands out", (
    tester,
  ) async {
    const p = LxPalette.light;
    Color? iconColor(IconData icon) =>
        tester.widget<Icon>(find.byIcon(icon)).color;
    Color? actionColor(String action) =>
        tester.widget<Text>(find.textContaining(action)).textSpan?.style?.color;
    // Every color the card draws its icons and words in.
    Set<Color?> colors() => {
      for (final icon in tester.widgetList<Icon>(find.byType(Icon))) icon.color,
      for (final text in tester.widgetList<Text>(find.byType(Text)))
        text.style?.color,
    };

    // A finished call shows its kind's icon, quiet.
    const searched = ToolTitle(action: "Searched the web for", detail: "x");
    await pumpCall(
      tester,
      searched,
      ToolStatus.done,
      [],
      null,
      null,
      "web_search",
    );
    expect(iconColor(LxIcons.search), p.fgTertiary);
    expect(colors(), isNot(contains(p.success)));
    // Its action is quieter than a reply's words.
    expect(actionColor("Searched"), p.fgSecondary);
    // A tool with no icon of its own has the tool icon.
    await pumpCall(tester, searched, ToolStatus.done, [], null, null, "other");
    expect(iconColor(LxIcons.tool), p.fgTertiary);

    // A failure is routine: said, and why, in no color.
    const read = ToolTitle(action: "Read", detail: "example.com");
    const forbidden = [TextOutputPart(text: "403 Forbidden")];
    await pumpCall(
      tester,
      read,
      ToolStatus.failed,
      forbidden,
      null,
      null,
      "read_page",
    );
    expect(iconColor(LxIcons.file), p.fgTertiary);
    expect(find.text("Failed"), findsOne);
    expect(find.text("403 Forbidden"), findsOne);
    expect(colors(), isNot(contains(p.error)));

    // A wait asks for the user, so it has a color, and its action is strong.
    await pumpCall(tester, read, ToolStatus.waiting);
    expect(iconColor(LxIcons.pending), p.warning);
    expect(actionColor("Read"), p.foreground);
  });

  testWidgets("a working call shows its spinner, then its clock alone", (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    const title = ToolTitle(action: "Ran");
    for (final status in [ToolStatus.writing, ToolStatus.running]) {
      await pumpCall(tester, title, status);
      expect(find.bySemanticsLabel(RegExp("Working")), findsOne);
      expect(find.text("Writing"), findsNothing);
      expect(find.text("Running"), findsNothing);
    }
    for (final (status, word) in [
      (ToolStatus.denied, "Denied"),
      (ToolStatus.failed, "Failed"),
    ]) {
      await pumpCall(tester, title, status);
      expect(find.text(word), findsOne);
    }

    // Hours ago, so the count holds however long the test takes. Written,
    // then run, it counts from when it first showed.
    final since = DateTime.now().subtract(const Duration(hours: 2));
    final ms = since.millisecondsSinceEpoch;
    for (final status in [ToolStatus.writing, ToolStatus.running]) {
      await pumpCall(tester, title, status, const [], ms);
      expect(find.textContaining(RegExp(r"^2 h")), findsOne);
      await tester.pump(const Duration(seconds: 1));
      expect(find.textContaining(RegExp(r"^2 h")), findsOne);
    }
    semantics.dispose();
  });

  testWidgets("a command that exited non-zero names its status", (
    tester,
  ) async {
    const output = [
      TextOutputPart(text: "ls: no such file\n\nCommand exited with code 1"),
    ];
    const title = ToolTitle(action: "Ran", detail: "ls ~/notes");
    await pumpCall(tester, title, ToolStatus.failed, output, null, 1);
    expect(find.text("Exit 1"), findsOne);
    expect(find.text("Failed"), findsNothing);
    expect(find.text("ls: no such file"), findsOne);
  });

  testWidgets("a command's exit status shows once, and any other reason", (
    tester,
  ) async {
    const title = ToolTitle(action: "Ran", detail: "exit 3");
    const exited = "Command exited with code 3";
    for (final text in [exited, "\n\n \n\n$exited"]) {
      final output = [TextOutputPart(text: text)];
      await pumpCall(tester, title, ToolStatus.failed, output, null, 3);
      expect(find.text("Exit 3"), findsOne);
      expect(find.textContaining(exited), findsNothing);
    }
    // Any other status is the line, after output or none.
    for (final why in [
      "Command timed out after 30 seconds",
      "Command was killed",
      "The command's runner failed; its exit status is unknown.",
    ]) {
      for (final text in [why, "starting\n\n$why"]) {
        final output = [TextOutputPart(text: text)];
        await pumpCall(tester, title, ToolStatus.failed, output);
        expect(find.text("Failed"), findsOne);
        expect(find.text(why), findsOne);
      }
    }
    // As is a command's refusal, and another tool's first line.
    const refused = "Invalid timeout: must be a finite number of seconds";
    const output = [TextOutputPart(text: refused)];
    await pumpCall(tester, title, ToolStatus.failed, output);
    expect(find.text(refused), findsOne);
    const read = [TextOutputPart(text: "No such file\n\nTry list")];
    await pumpCall(tester, title, ToolStatus.failed, read, null, null, "read");
    expect(find.text("No such file"), findsOne);
  });

  test("a wait's label gains how long it has run, after 5 s", () {
    final now = DateTime(2026, 12, 2, 18);
    String? label(String? label, Duration ago) =>
        waitedLabel(label, now.subtract(ago).millisecondsSinceEpoch, now: now);
    expect(label("Thinking", const Duration(seconds: 4)), "Thinking");
    expect(label("Thinking", const Duration(seconds: 12)), "Thinking · 12 s");
    expect(
      label("Thinking", const Duration(minutes: 1, seconds: 5)),
      "Thinking · 1 min 5 s",
    );
    // A working call's clock shows alone, from 5 s.
    expect(label(null, const Duration(seconds: 4)), null);
    expect(label(null, const Duration(seconds: 12)), "12 s");
  });

  testWidgets("the card starts closed in every status", (tester) async {
    for (final status in ToolStatus.values) {
      // A failed call shows its output's first line, closed.
      await pumpCall(tester, const ToolTitle(action: "Ran"), status, const [
        TextOutputPart(text: "first\nsecond"),
      ]);
      expect(find.text("Ran"), findsOne);
      expect(find.text("Output"), findsNothing);
      expect(find.textContaining("second"), findsNothing);
    }
  });

  testWidgets("closed, a failed call shows why, and the files it gave back", (
    tester,
  ) async {
    const file = AttachmentView(
      hash: "h",
      name: "notes.txt",
      mediaType: "text/plain",
      size: 5,
    );
    await pumpCall(tester, const ToolTitle(action: "Ran"), ToolStatus.failed, [
      const TextOutputPart(text: "\n  cat: notes.txt: No such file \nmore"),
      const FileOutputPart(file: file),
    ]);
    final why = tester.widget<Text>(find.text("cat: notes.txt: No such file"));
    expect((why.maxLines, why.overflow), (1, TextOverflow.ellipsis));
    expect(find.widgetWithText(FileChip, "notes.txt"), findsOne);
    expect(find.text("Output"), findsNothing);
  });

  testWidgets("says what it did for good once opened, closed if it failed", (
    tester,
  ) async {
    const maybe = EffectView(what: "May have sent a mail", detail: "{}");
    const emailing = ToolTitle(action: "Emailing", detail: "a@x.io");
    await pumpCall(
      tester,
      emailing,
      ToolStatus.failed,
      const [],
      null,
      null,
      "send_mail",
      const [maybe],
    );
    final line = tester.widget<Text>(find.text("May have sent a mail"));
    expect((line.maxLines, line.overflow), (1, TextOverflow.ellipsis));

    // Opened, a finished call says it.
    const emailed = ToolTitle(action: "Emailed", detail: "a@x.io");
    const sent = EffectView(what: "Sent a mail", detail: '{"to": ["a@x.io"]}');
    await pumpCall(
      tester,
      emailed,
      ToolStatus.done,
      const [],
      null,
      null,
      "send_mail",
      const [sent],
    );
    const note = "Sent a mail  Going back won't undo this action";
    expect(find.text(note), findsNothing);
    await tester.tap(find.textContaining("Emailed"));
    await tester.pumpAndSettle();
    expect(find.text(note), findsOne);
    expect(find.text("Details"), findsOne);
  });

  test("a failure's line is its first that isn't blank, cut", () {
    expect(failureLine(" \n\n  no such file\r\nmore"), "no such file");
    expect(failureLine("x" * 5000), "${"x" * 199}…");
    expect(failureLine("x" * 200), "x" * 200);
    expect(failureLine("😀" * 201), "${"😀" * 199}…");
    expect(failureLine(" \n "), isNull);
  });
}
