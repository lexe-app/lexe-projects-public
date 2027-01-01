// The model of a chat's tabs: which one shows as they open and close, which
// places are one tab's, what each goes by, and when a chat's go.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show ChatsUpdate, LockedSessionView, SessionUpdate, SignedOutSessionView;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/files.dart' show FilesPlace;
import 'package:lexe_bot/tabs.dart' show ChatTabs, tabName, tabPanelsOf;

import 'fixtures.dart';

FilesPlace _place(
  String folder, {
  String? file,
  bool trash = false,
  String home = "cloud",
}) => (home: home, folder: folder, file: file, trash: trash);

/// Each tab's folder, with a star on the one shown.
String _folders(ChatTabs tabs) => [
  for (final tab in tabs.tabs)
    "${tab.place.folder}${tab.id == tabs.current?.id ? "*" : ""}",
].join(" ");

void main() {
  (TestStore, ChatTabs) start(List<String> folders) {
    final t = TestStore()..signIn();
    final tabs = tabPanelsOf(t.store).of("a");
    folders.map(_place).forEach(tabs.open);
    return (t, tabs);
  }

  test(
    "a place opens last, and shows; the tab at it already comes forward",
    () {
      final (_, tabs) = start(["a", "b", "c"]);
      expect(_folders(tabs), "a b c*");
      tabs.open(_place("a"));
      expect(_folders(tabs), "a* b c");
      tabs.open(_place("a"), fresh: true);
      expect(_folders(tabs), "a b c a*");
    },
  );

  test("a file is one place whatever its folder, and so is a home's Trash", () {
    final (_, tabs) = start(["a"]);
    tabs
      ..open(_place("a", file: "a/x"))
      ..open(_place("b", file: "a/x"))
      ..open(_place("a", trash: true))
      ..open(_place("b", trash: true));
    expect(tabs.tabs, hasLength(3));
    tabs.open(_place("a", home: "laptop"));
    expect(tabs.tabs, hasLength(4));
  });

  test("closing the tab shown shows the one after it, else the one before", () {
    final (_, tabs) = start(["a", "b", "c"]);
    final [a, b, c] = [for (final tab in tabs.tabs) tab.id];
    tabs
      ..choose(b)
      ..close(a);
    expect(_folders(tabs), "b* c");
    tabs.close(b);
    expect(_folders(tabs), "c*");
    // A tab gone is none to choose.
    tabs.choose(b);
    expect(_folders(tabs), "c*");
    tabs.close(c);
    expect(tabs.current, isNull);
    expect(tabs.shown, isFalse);
  });

  test("a hidden panel keeps its tabs, and opening a place shows it", () {
    final (_, tabs) = start(["a", "b"]);
    tabs.hide();
    expect(tabs.shown, isFalse);
    expect(_folders(tabs), "a b*");
    tabs.open(_place("a"));
    expect(tabs.shown, isTrue);
  });

  test("a tab follows its browser's moves", () {
    final (_, tabs) = start(["a", "b"]);
    tabs.move(tabs.tabs.first.id, _place("z"));
    expect(_folders(tabs), "z b*");
  });

  test("a tab goes by its file, its folder, its home or the Trash", () {
    expect(tabName(_place("a", file: "a/x.md"), "Cloud"), "x.md");
    expect(tabName(_place("~/a/b/"), "Cloud"), "b");
    expect(tabName(_place(""), "Cloud"), "Cloud");
    expect(tabName(_place("~"), "Cloud"), "Cloud");
    expect(tabName(_place(""), null), "Files");
    expect(tabName(_place("a", trash: true), "Cloud"), "Trash");
  });

  test("each chat has its own, which go as the chat is deleted", () {
    final (t, tabs) = start(["a"]);
    final panels = tabPanelsOf(t.store);
    t.apply(
      ChatsUpdate(chats: [chatSummary("a", "One"), chatSummary("b", "Two")]),
    );
    panels.of("b").open(_place("b"));
    expect(_folders(tabs), "a*");

    t.apply(ChatsUpdate(chats: [chatSummary("b", "Two")]));
    expect(panels.of("a").tabs, isEmpty);
    expect(panels.of("b").tabs, hasLength(1));
  });

  test("a sign-out ends them, and a lock doesn't", () {
    final (t, _) = start(["a"]);
    final panels = tabPanelsOf(t.store);
    t.apply(
      SessionUpdate(session: LockedSessionView(account: readyAccount.number)),
    );
    expect(panels.of("a").tabs, hasLength(1));
    t.apply(
      const SessionUpdate(
        session: SignedOutSessionView(signUpUnfinished: false),
      ),
    );
    expect(panels.of("a").tabs, isEmpty);
  });
}
