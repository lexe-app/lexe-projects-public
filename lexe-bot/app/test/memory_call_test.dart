// A call in a chat that changed its home, once it ends: a memory tool's
// links to what the home remembers, which opens Settings at its block, a
// write's to the file it wrote, which opens Files at it, and
// `set_about_user`'s to what the user set about themselves.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AsleepHomeState,
        Block,
        HomesUpdate,
        ListFilesIntent,
        MemoryView,
        ReadFileIntent,
        RunView,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/memory.dart' show memoryTools;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/files.dart' show FilesPage;
import 'package:lexe_bot/route/tabs.dart' show ChatWithTabs;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, ToolCallCard;
import 'package:lexe_bot/widget/markdown.dart' show OpenFile;
import 'package:lexe_bot/widget/memory.dart' show HomeMemory;

import 'fixtures.dart';
import 'settings_fixture.dart' show overviewSettings;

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
  effects: const [],
  watch: false,
);

/// Shows `call` as a chat does, whose links call `onMemory`, `onAbout` and
/// `onFile`.
Future<void> pumpCall(
  WidgetTester tester,
  ToolCallBlockContent call, {
  VoidCallback? onMemory,
  VoidCallback? onAbout,
  OpenFile? onFile,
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
                onMemory: onMemory ?? () {},
                onAbout: onAbout ?? () {},
                onFile: onFile ?? (_, {folder = false}) {},
                onBrowser: ({required control}) {},
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

const link = "What your agent remembers";

const fileLink = "Open in Files";

/// A write's input, of the file at `path`.
String wrote(String path) => '{"path": "$path", "content": "# Summary"}';

void main() {
  testWidgets("a call that ended, done or refused, links to what it "
      "remembers; a running one, not yet", (tester) async {
    for (final name in [
      "remember",
      "edit_memory",
      "change_memory",
      "bump_memory",
      "forget_memory",
    ]) {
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

  testWidgets("a memory tool's call shows the memory's icon", (tester) async {
    for (final name in memoryTools) {
      await pumpCall(tester, call(name));
      // The call's own, and its link's.
      expect(find.byIcon(LxIcons.memory), findsExactly(2), reason: name);
    }
  });

  testWidgets("the link opens Settings at the chat's home's memory", (
    tester,
  ) async {
    tester.view.physicalSize =
        const Size(1280, 820) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()
      ..signIn()
      ..apply(
        HomesUpdate(
          homes: cloudIn(
            const AsleepHomeState(),
            memory: const MemoryView(
              canEdit: true,
              text: "",
              entries: [],
              len: 0,
              maxLen: 8000,
            ),
          ),
        ),
      )
      ..apply(overviewSettings());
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

    // The finished turn's call is in its steps, which open first.
    await tester.tap(find.text("1 step"));
    await tester.pumpAndSettle();
    await tester.tap(find.text(link));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(TextButton, "Settings"), findsOne);
    final block = find.byWidgetPredicate(
      (widget) => widget is HomeMemory && widget.home.id == chatView.home,
    );
    expect(tester.widget<HomeMemory>(block).reveal, isTrue);
    expect(
      find
          .descendant(of: block, matching: find.text("Add a memory"))
          .hitTestable(),
      findsOne,
    );
  });

  testWidgets("a call to set_about_user that ended, done or refused, links "
      "to About you; a running one, not yet", (tester) async {
    for (final status in [ToolStatus.done, ToolStatus.failed]) {
      var opened = 0;
      await pumpCall(
        tester,
        call("set_about_user", status),
        onAbout: () => opened++,
      );
      await tester.tap(find.text("About you"));
      expect(opened, 1);
    }
    await pumpCall(tester, call("set_about_user", ToolStatus.running));
    expect(find.text("About you"), findsNothing);
  });

  testWidgets("its link opens Settings at About you", (tester) async {
    tester.view.physicalSize =
        const Size(1280, 820) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()
      ..signIn()
      ..apply(overviewSettings());
    t.openChat([
      userBlock("u", "Call me Robert"),
      Block(key: "c", at: 3, content: call("set_about_user")),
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

    // The finished turn's call is in its steps, which open first.
    await tester.tap(find.text("1 step"));
    await tester.pumpAndSettle();
    await tester.tap(find.text("About you"));
    await tester.pumpAndSettle();
    expect(find.text("You").hitTestable(), findsOne);
    expect(find.text("Name").hitTestable(), findsOne);
  });

  testWidgets("a write that ended links to the file it wrote, as the web's "
      "does; a read, a running write or one with no path, not", (tester) async {
    for (final name in ["write", "edit", "write_file"]) {
      final opened = <String>[];
      await pumpCall(
        tester,
        call(name, ToolStatus.done, wrote("~/notes/summary.md")),
        onFile: (path, {folder = false}) => opened.add(path),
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
    final t = TestStore()
      ..signIn()
      ..apply(overviewSettings());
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
        home: Scaffold(
          body: ChatWithTabs(
            store: t.store,
            onComposer: () {},
            child: ChatPane(store: t.store),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    // The finished turn's call is in its steps, which open first.
    await tester.tap(find.text("1 step"));
    await tester.pumpAndSettle();
    await tester.tap(find.text(fileLink));
    await tester.pump();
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
