// A call in a chat that changed its home, once it ends: a memory tool's
// links to what the home remembers, which opens Settings at its block, and
// a write's to the file it wrote, which opens Files at it.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        Block,
        ListFilesIntent,
        ReadFileIntent,
        RunView,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/files.dart' show FilesPage;
import 'package:lexe_bot/route/settings.dart' show SettingsPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, ToolCallCard;
import 'package:lexe_bot/widget/memory.dart' show HomeMemory;

import 'fixtures.dart';

/// A call to `name` with `input`, in `status`.
ToolCallBlockContent call(
  String name, [
  ToolStatus status = ToolStatus.done,
  String input = "{}",
]) => ToolCallBlockContent(
  node: "n-call",
  name: name,
  title: ToolTitle(action: name),
  input: input,
  status: status,
  output: const [],
  watch: false,
);

/// Shows `call` as a chat does, whose links call `onMemory` and `onFile`.
Future<void> pumpCall(
  WidgetTester tester,
  ToolCallBlockContent call, {
  VoidCallback? onMemory,
  ValueChanged<String>? onFile,
}) async {
  final t = TestStore()..signIn();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: Center(
          child: SizedBox(
            width: 360,
            child: ToolCallCard(
              call: call,
              actions: BlockActions(
                dispatch: t.store.dispatch,
                send: (_) {},
                picture: t.store.picture,
                blocks: t.store.blocks,
                models: t.store.models,
                homes: t.store.homes,
                modelName: t.store.modelName,
                chat: "a",
                run: RunView.idle,
                onEdit: (_) {},
                onCredits: () {},
                onMemory: onMemory ?? () {},
                onFile: onFile ?? (_) {},
                onBrowser: ({required control}) {},
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

const link = "What it remembers";

const fileLink = "Open in Files";

/// A write's input, of the file at `path`.
String wrote(String path) => '{"path": "$path", "content": "# Summary"}';

void main() {
  testWidgets("a call that ended, done or refused, links to what it "
      "remembers; a running one, not yet", (tester) async {
    for (final name in ["remember", "edit_memory"]) {
      for (final status in [ToolStatus.done, ToolStatus.failed]) {
        var opened = 0;
        await pumpCall(tester, call(name, status), onMemory: () => opened++);
        await tester.tap(find.text(link));
        expect(opened, 1);
      }
      await pumpCall(tester, call(name, ToolStatus.running));
      expect(find.text(link), findsNothing);
    }
  });

  testWidgets("the link opens Settings at the chat's home's memory", (
    tester,
  ) async {
    tester.view.physicalSize =
        const Size(1280, 820) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()..signIn();
    t.openChat([
      userBlock("u", "Remember I like tea"),
      Block(key: "c", at: 3, content: call("remember")),
    ]);
    await tester.pumpWidget(
      AppearanceScope(
        appearance: Appearance(ThemeMode.system),
        child: MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: ChatPane(store: t.store)),
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text(link));
    await tester.pumpAndSettle();
    expect(
      tester.widget<SettingsPage>(find.byType(SettingsPage)).memoryOf,
      chatView.home,
    );
    final block = find.byWidgetPredicate(
      (widget) => widget is HomeMemory && widget.home.id == chatView.home,
    );
    expect(tester.widget<HomeMemory>(block).reveal, isTrue);
    expect(
      find
          .descendant(of: block, matching: find.byType(TextField))
          .hitTestable(),
      findsOne,
    );
  });

  testWidgets("a write that ended links to the file it wrote, as the web's "
      "does; a read, a running write or one with no path, not", (tester) async {
    for (final name in ["write", "edit", "write_file"]) {
      final opened = <String>[];
      await pumpCall(
        tester,
        call(name, ToolStatus.done, wrote("~/notes/summary.md")),
        onFile: opened.add,
      );
      await tester.tap(find.text(fileLink));
      expect(opened, ["~/notes/summary.md"], reason: name);
    }
    for (final shown in [
      call("read", ToolStatus.done, wrote("~/notes/summary.md")),
      call("write", ToolStatus.running, wrote("~/notes/summary.md")),
      call("write", ToolStatus.failed, wrote("~/notes/summary.md")),
      call("write", ToolStatus.done, wrote("")),
      call("write", ToolStatus.done, "not json"),
    ]) {
      await pumpCall(tester, shown);
      expect(find.text(fileLink), findsNothing, reason: shown.input);
    }
  });

  testWidgets("the link opens Files at the file, in its folder, on the "
      "chat's home", (tester) async {
    tester.view.physicalSize =
        const Size(1280, 820) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()..signIn();
    t.openChat([
      userBlock("u", "Sum up my notes"),
      Block(
        key: "c",
        at: 3,
        content: call("write", ToolStatus.done, wrote("~/notes/summary.md")),
      ),
    ]);
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: t.store)),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text(fileLink));
    await tester.pumpAndSettle();
    final files = tester.widget<FilesPage>(find.byType(FilesPage));
    expect((files.home, files.file), (chatView.home, "~/notes/summary.md"));
    expect(
      t.dispatched,
      containsAllInOrder([
        ListFilesIntent(home: chatView.home, path: "~/notes"),
        ReadFileIntent(home: chatView.home, path: "~/notes/summary.md"),
      ]),
    );
  });
}
