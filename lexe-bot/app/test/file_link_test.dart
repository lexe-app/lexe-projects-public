// A link in a chat to a file or a folder on its home's computer, which opens
// Files at it, in a tab beside the chat.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AssistantBlockContent,
        Block,
        FileInline,
        ListFilesIntent,
        ParagraphMdBlock,
        ReadFileIntent,
        TextInline;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/files.dart' show FilesPage;
import 'package:lexe_bot/route/tabs.dart' show ChatWithTabs;
import 'package:lexe_bot/style.dart' show LxTheme;

import 'fixtures.dart';

const reply = Block(
  key: "r",
  at: 2,
  content: AssistantBlockContent(
    node: "n-r",
    markdown: [
      ParagraphMdBlock(
        inlines: [
          TextInline(text: "Saved to "),
          FileInline(
            path: "~/notes/trip.md",
            folder: false,
            inlines: [TextInline(text: "trip.md")],
          ),
          TextInline(text: " in "),
          FileInline(
            path: "~/notes",
            folder: true,
            inlines: [TextInline(text: "my folder")],
          ),
        ],
      ),
    ],
    streaming: false,
    model: "deepseek-v4.1-flash",
  ),
);

void main() {
  /// Taps the link labelled `label` in a chat; the Files page it opened, and
  /// what the client was asked for.
  Future<(FilesPage, TestStore)> tapped(
    WidgetTester tester,
    String label,
  ) async {
    tester.view.physicalSize =
        const Size(1280, 820) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()..signIn();
    t.openChat([userBlock("u", "Save my notes"), reply]);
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
    await tester.tapOnText(find.textRange.ofSubstring(label));
    await tester.pump();
    return (tester.widget<FilesPage>(find.byType(FilesPage)), t);
  }

  testWidgets("a file's link opens Files at the file, on the chat's home", (
    tester,
  ) async {
    final (files, t) = await tapped(tester, "trip.md");
    expect((files.home, files.file), (chatView.home, "~/notes/trip.md"));
    expect(
      t.dispatched,
      containsAllInOrder([
        ListFilesIntent(home: chatView.home, path: "~/notes"),
        ReadFileIntent(home: chatView.home, path: "~/notes/trip.md"),
      ]),
    );
  });

  testWidgets("a folder's link opens Files at the folder", (tester) async {
    final (files, t) = await tapped(tester, "my folder");
    expect((files.home, files.folder), (chatView.home, "~/notes"));
    expect(
      t.dispatched,
      contains(ListFilesIntent(home: chatView.home, path: "~/notes")),
    );
    expect(t.dispatched.whereType<ReadFileIntent>(), isEmpty);
  });
}
