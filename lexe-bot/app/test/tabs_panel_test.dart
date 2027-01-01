// A chat's panel in the app: its button, its tabs from links and "+", how
// each width of window shows it, what an edit of a file in it holds back, and
// Files opened over it.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AssistantBlockContent,
        Block,
        BlocksUpdate,
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        CloseFileIntent,
        FileEntryView,
        FileInline,
        FileKind,
        FolderView,
        ForkIntent,
        HomeFilesView,
        HomesUpdate,
        ListFilesIntent,
        ListedFolderState,
        OpenChatIntent,
        ParagraphMdBlock,
        ReadFileIntent,
        RunView,
        TextInline,
        ToolCallBlockContent,
        ToolStatus,
        ToolTitle,
        ViewingIntent;
import 'package:flutter/gestures.dart' show kTertiaryButton;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/file_edit.dart' show editsOf;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/route/files.dart' show FilesPage;
import 'package:lexe_bot/tabs.dart' show tabPanelsOf;
import 'package:lexe_bot/widget/chats.dart' show ChatTile, ChatsList;
import 'package:lexe_bot/widget/composer.dart' show Composer, ComposerState;
import 'package:lexe_bot/widget/file_edit.dart' show FileText;

import 'drops.dart' show desktop;
import 'fixtures.dart';

const _wide = Size(1280, 800);
const _middle = Size(900, 800);
const _phone = Size(390, 800);

const _reply = Block(
  key: "r",
  at: 2,
  content: AssistantBlockContent(
    node: "n-r",
    markdown: [
      ParagraphMdBlock(
        inlines: [
          FileInline(
            path: "notes/a.txt",
            folder: false,
            inlines: [TextInline(text: "one file")],
          ),
          TextInline(text: " and "),
          FileInline(
            path: "notes/b.txt",
            folder: false,
            inlines: [TextInline(text: "another")],
          ),
          TextInline(text: " in "),
          FileInline(
            path: "notes",
            folder: true,
            inlines: [TextInline(text: "the notes")],
          ),
        ],
      ),
    ],
    streaming: false,
    model: "deepseek-v4.1-flash",
  ),
);

/// Lets what was asked for show: a file that loads turns its circle for good.
Future<void> _pass(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
  await tester.pump(const Duration(seconds: 1));
}

void _resize(WidgetTester tester, Size window) {
  tester.view.physicalSize = window;
  tester.view.devicePixelRatio = 1;
}

/// The cloud home with "notes" listed, and "notes/a.txt" read as "one".
void _answer(TestStore t) => t.apply(
  HomesUpdate(
    homes: [
      cloudWith(
        HomeFilesView(
          changesFiles: true,
          hasTrash: false,
          folder: const FolderView(
            path: "notes",
            state: ListedFolderState(
              entries: [
                FileEntryView(
                  name: "a.txt",
                  kind: FileKind.file,
                  size: 3,
                  hidden: false,
                  kept: false,
                ),
              ],
              more: false,
              readOnly: false,
            ),
            trashes: false,
          ),
          file: textFile("one"),
        ),
      ),
      homes.last,
    ],
  ),
);

/// The app in a window of `window`, with chats "a" and "b", and "a" open.
Future<TestStore> _open(WidgetTester tester, Size window) async {
  _resize(tester, window);
  addTearDown(tester.view.reset);
  final t = TestStore()..signIn();
  t.apply(
    ChatsUpdate(
      chats: [
        chatSummary("a", "Look at my notes"),
        chatSummary("b", "Plan a trip"),
      ],
    ),
  );
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await _pass(tester);
  await tester.tap(find.widgetWithText(ChatTile, "Look at my notes"));
  t.openChat([userBlock("u", "Save my notes"), _reply]);
  await _pass(tester);
  return t;
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await _pass(tester);
}

Future<void> _link(WidgetTester tester, String label) async {
  await tester.tapOnText(find.textRange.ofSubstring(label));
  await _pass(tester);
}

final Finder _show = find.byTooltip("Show tabs");
final Finder _hide = find.byTooltip("Hide tabs");
final Finder _browser = find.byType(FilesPage);
final Finder _strip = find.byType(TabBar);

/// The tab named `name` in the strip.
Finder _tab(String name) =>
    find.descendant(of: _strip, matching: find.text(name));

/// The close button of the tab named `name`.
Finder _close(String name) => find.descendant(
  of: find.ancestor(of: _tab(name), matching: find.byType(Row)).first,
  matching: find.byTooltip("Close tab"),
);

/// The names in the strip, in order.
List<String> _names(WidgetTester tester) => [
  for (final text in tester.widgetList<Text>(
    find.descendant(of: _strip, matching: find.byType(Text)),
  ))
    text.data!,
];

/// Edits "notes/a.txt", in the tab shown, to "two".
Future<void> _edit(WidgetTester tester, TestStore t) async {
  _answer(t);
  await _pass(tester);
  await _tap(tester, find.text("Edit"));
  await tester.enterText(find.byType(FileText), "two");
  await _pass(tester);
  expect(editsOf(t.store).atStake, isTrue);
}

final Finder _asks = find.text("Discard changes?");

void main() {
  group("In a wide window", () {
    testWidgets("the button opens the home's files beside the chat, and hides "
        "and shows them, the tab kept", (tester) async {
      final t = await _open(tester, _wide);
      await _tap(tester, _show);
      expect(
        t.dispatched,
        contains(const ListFilesIntent(home: "cloud", path: "")),
      );
      expect(_names(tester), ["Cloud"]);
      final chat = tester.getRect(find.byType(ChatPane));
      final files = tester.getRect(_browser);
      expect(chat.right, files.left);
      // Three fifths of the room past the chats.
      expect(files.width, closeTo((1280 - 301) * 3 / 5, 1));

      // The button stays where it was.
      final at = tester.getCenter(_hide);
      await _tap(tester, _hide);
      expect(_browser, findsNothing);
      expect(find.text("1 tab"), findsOneWidget);
      expect(tester.getCenter(_show).dx, closeTo(at.dx, 1));
      await _tap(tester, _show);
      expect(_names(tester), ["Cloud"]);
    });

    testWidgets("a link opens its file or folder in a tab, or brings its tab "
        "forward", (tester) async {
      final t = await _open(tester, _wide);
      await _link(tester, "one file");
      await _link(tester, "another");
      await _link(tester, "the notes");
      expect(_names(tester), ["a.txt", "b.txt", "notes"]);
      expect(_browser, findsOneWidget);

      t.dispatched.clear();
      await _link(tester, "one file");
      expect(_names(tester), hasLength(3));
      expect(t.dispatched, const [
        ListFilesIntent(home: "cloud", path: "notes"),
        ReadFileIntent(home: "cloud", path: "notes/a.txt"),
      ]);
      expect(tester.takeException(), isNull);
    });

    testWidgets(
      "a tab chosen closes the other's file before it reads its own",
      (tester) async {
        final t = await _open(tester, _wide);
        await _link(tester, "one file");
        await _link(tester, "another");
        t.dispatched.clear();
        await _tap(tester, _tab("a.txt"));
        expect(t.dispatched, const [
          CloseFileIntent(home: "cloud"),
          ListFilesIntent(home: "cloud", path: "notes"),
          ReadFileIntent(home: "cloud", path: "notes/a.txt"),
        ]);
      },
    );

    testWidgets("+ opens another browser, and a tab goes by where it moves", (
      tester,
    ) async {
      final t = await _open(tester, _wide);
      await _tap(tester, _show);
      await _tap(tester, find.byTooltip("New tab"));
      expect(_names(tester), ["Cloud", "Cloud"]);
      _answer(t);
      await _pass(tester);
      await _tap(tester, find.text("a.txt"));
      expect(_names(tester), ["Cloud", "a.txt"]);
    });

    testWidgets("its button and a middle click close a tab, and the last gives "
        "the message box the focus", (tester) async {
      await _open(tester, _wide);
      await _link(tester, "one file");
      await _link(tester, "another");
      await _tap(tester, _close("b.txt"));
      expect(_names(tester), ["a.txt"]);

      await tester.tap(_tab("a.txt"), buttons: kTertiaryButton);
      await _pass(tester);
      expect(_browser, findsNothing);
      expect(_show, findsOneWidget);
      final composer = tester.state<ComposerState>(find.byType(Composer));
      expect(composer.focusNode.hasFocus, isTrue);
    }, variant: desktop);

    testWidgets("Escape in the panel gives the message box the focus", (
      tester,
    ) async {
      final t = await _open(tester, _wide);
      await _link(tester, "one file");
      _answer(t);
      await _pass(tester);
      await _tap(tester, find.byType(FileText));
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await _pass(tester);
      final composer = tester.state<ComposerState>(find.byType(Composer));
      expect(composer.focusNode.hasFocus, isTrue);
      expect(_browser, findsOneWidget);
    }, variant: desktop);

    testWidgets("many tabs get narrower, then scroll to the one shown", (
      tester,
    ) async {
      await _open(tester, _wide);
      await _link(tester, "one file");
      for (var i = 0; i < 9; i++) {
        await _tap(tester, find.byTooltip("New tab"));
      }
      expect(tester.takeException(), isNull);
      expect(_names(tester), hasLength(10));
      final strip = tester.getRect(_strip);
      final last = tester.getRect(_tab("Cloud").last);
      expect(last.right, lessThan(strip.right));
      expect(tester.getRect(_tab("a.txt")).right, lessThan(strip.left));
    });

    testWidgets("tabs share the strip's room before they scroll", (
      tester,
    ) async {
      await _open(tester, const Size(1440, 800));
      await _link(tester, "the notes");
      for (var i = 0; i < 3; i++) {
        await _tap(tester, find.byTooltip("New tab"));
      }
      final strip = tester.state<ScrollableState>(
        find.descendant(of: _strip, matching: find.byType(Scrollable)),
      );
      expect(strip.position.maxScrollExtent, 0);
    });

    testWidgets("large text puts the panel in the chat's place", (
      tester,
    ) async {
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await _open(tester, _wide);
      await _tap(tester, _show);
      expect(find.byType(ChatPane), findsNothing);
      expect(_browser, findsOneWidget);
    });

    testWidgets("each chat shows its own tabs", (tester) async {
      final t = await _open(tester, _wide);
      await _link(tester, "one file");
      await _tap(tester, find.widgetWithText(ChatTile, "Plan a trip"));
      t.apply(const ChatUpdate(chat: _other));
      await _pass(tester);
      expect(_browser, findsNothing);
      expect(find.textContaining("1 tab"), findsNothing);

      t.openChat([userBlock("u", "Save my notes"), _reply]);
      await _pass(tester);
      expect(_names(tester), ["a.txt"]);
    });
  });

  group("The panel's edge", () {
    double width(WidgetTester tester) => tester.getSize(_browser).width;

    /// Presses the edge and moves it `dx` to the right, for the test to let go.
    Future<TestGesture> drag(WidgetTester tester, double dx) async {
      final edge = tester.getTopLeft(_browser) + const Offset(0, 200);
      final gesture = await tester.startGesture(edge);
      // Past what a tap may stray, then the rest.
      await gesture.moveBy(Offset(dx.sign * 30, 0));
      await gesture.moveBy(Offset(dx - dx.sign * 30, 0));
      await tester.pump();
      return gesture;
    }

    double opacity(WidgetTester tester) => tester
        .widget<Opacity>(
          find.ancestor(of: _strip, matching: find.byType(Opacity)).first,
        )
        .opacity;

    testWidgets("sets the width by a drag, for every chat, within its limits", (
      tester,
    ) async {
      final t = await _open(tester, _wide);
      await _link(tester, "one file");
      final was = width(tester);
      await (await drag(tester, 50)).up();
      await _pass(tester);
      expect(width(tester), closeTo(was - 50, 1));

      await (await drag(tester, -400)).up();
      await _pass(tester);
      expect(tester.getSize(find.byType(ChatPane)).width, 360);
      await (await drag(tester, 300)).up();
      await _pass(tester);
      expect(width(tester), 400);
      expect(opacity(tester), 1);

      await _tap(tester, find.widgetWithText(ChatTile, "Plan a trip"));
      t.apply(const ChatUpdate(chat: _other));
      await _pass(tester);
      await _tap(tester, _show);
      expect(width(tester), 400);
      expect(tester.takeException(), isNull);
    });

    testWidgets("fades the panel where a drag would hide it, and let go there "
        "hides it, its width kept", (tester) async {
      await _open(tester, _wide);
      await _link(tester, "one file");
      await (await drag(tester, 50)).up();
      await _pass(tester);
      final was = width(tester);

      final gesture = await drag(tester, was - 200);
      expect(opacity(tester), lessThan(1));
      await gesture.moveBy(const Offset(-100, 0));
      await tester.pump();
      expect(opacity(tester), 1);
      await gesture.moveBy(const Offset(100, 0));
      await gesture.up();
      await _pass(tester);
      expect(_browser, findsNothing);

      await _tap(tester, _show);
      expect(width(tester), was);
      expect(_names(tester), ["a.txt"]);
    });

    testWidgets("moves by the arrow keys while it has the focus", (
      tester,
    ) async {
      await _open(tester, _wide);
      await _link(tester, "one file");
      final was = width(tester);
      final edge = find.bySemanticsLabel("Panel width");
      Focus.of(
        tester.element(
          find.descendant(of: edge, matching: find.byType(MouseRegion)),
        ),
      ).requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
      await _pass(tester);
      expect(width(tester), closeTo(was + 16, 1));
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await _pass(tester);
      expect(width(tester), closeTo(was - 16, 1));
    });

    testWidgets("stays, at its width before, as the system takes a drag that "
        "would hide the panel", (tester) async {
      await _open(tester, _wide);
      await _link(tester, "one file");
      final was = width(tester);
      final gesture = await drag(tester, was - 200);
      expect(opacity(tester), lessThan(1));
      await gesture.cancel();
      await _pass(tester);
      expect(_browser, findsOneWidget);
      expect(width(tester), was);
      expect(opacity(tester), 1);
    });

    testWidgets("drops a drag as the window gets too narrow for it", (
      tester,
    ) async {
      await _open(tester, _wide);
      await _link(tester, "one file");
      final was = width(tester);
      final gesture = await drag(tester, was - 200);
      _resize(tester, _middle);
      await _pass(tester);
      _resize(tester, _wide);
      await _pass(tester);
      expect(opacity(tester), 1);
      expect(width(tester), was);
      await gesture.up();
      await _pass(tester);
      expect(_browser, findsOneWidget);
    });

    testWidgets("asks about an edit before it hides the panel", (tester) async {
      final t = await _open(tester, _wide);
      await _link(tester, "one file");
      await _edit(tester, t);
      await (await drag(tester, width(tester) - 200)).up();
      await _pass(tester);
      await _tap(tester, find.text("Keep editing"));
      expect(find.text("two"), findsOneWidget);
      expect(opacity(tester), 1);
    });
  });

  group("In a narrower window", () {
    testWidgets("the panel takes the chat's place beside the chats, and Chat "
        "and the system's back bring the chat back", (tester) async {
      final t = await _open(tester, _middle);
      final viewing = <String?>[];
      t.onDispatch = (intent) {
        if (intent is ViewingIntent) viewing.add(intent.chat);
      };
      await _link(tester, "one file");
      expect(find.byType(ChatsList), findsOneWidget);
      expect(find.byType(ChatPane), findsNothing);
      expect(tester.getRect(_browser).width, 900 - 301);
      expect(viewing, [null]);

      await _tap(tester, find.text("Chat"));
      expect(find.byType(ChatPane), findsOneWidget);
      expect(_browser, findsNothing);
      expect(viewing, [null, "a"]);

      await _tap(tester, _show);
      expect(_names(tester), ["a.txt"]);
      await tester.binding.handlePopRoute();
      await _pass(tester);
      expect(find.byType(ChatPane), findsOneWidget);
    });

    testWidgets("choosing a chat shows the chat, not its panel", (
      tester,
    ) async {
      await _open(tester, _middle);
      await _link(tester, "one file");
      await _tap(tester, find.widgetWithText(ChatTile, "Look at my notes"));
      expect(find.byType(ChatPane), findsOneWidget);
      expect(find.text("1 tab"), findsOneWidget);
    });
  });

  group("On a phone", () {
    testWidgets("the panel is a page over the chat, and going back keeps its "
        "tabs", (tester) async {
      final t = await _open(tester, _phone);
      await _link(tester, "one file");
      await tester.binding.handlePopRoute();
      await _pass(tester);
      expect(_browser, findsNothing);
      expect(find.byType(ChatPane), findsOneWidget);
      expect(t.dispatched.last, isNot(const OpenChatIntent()));

      await _link(tester, "another");
      expect(_names(tester), ["a.txt", "b.txt"]);
      await _tap(tester, find.byTooltip("Chat"));
      expect(find.byType(ChatPane), findsOneWidget);
      await _tap(tester, _show);
      expect(_names(tester), ["a.txt", "b.txt"]);
      expect(tester.takeException(), isNull);
    });

    testWidgets("a chat opened over the panel has its own, and the one under "
        "it leaves as the user goes back", (tester) async {
      final t = await _open(tester, _phone);
      await _link(tester, "one file");
      final home = tester.state<NavigatorState>(find.byType(Navigator).first);
      expect(home.canPop(), isTrue);
      tester
          .widget<PlatformMenuBar>(
            find.byType(PlatformMenuBar, skipOffstage: false),
          )
          .menus
          .whereType<PlatformMenu>()
          .firstWhere((menu) => menu.label == "File")
          .menus
          .firstWhere((item) => item.label == "New Chat")
          .onSelected!();
      t.apply(const ChatUpdate(chat: _other));
      await _pass(tester);
      await _tap(tester, _show);
      expect(_names(tester), ["Cloud"]);

      // Back to its chat, and past the other chat's panel to that chat.
      await tester.binding.handlePopRoute();
      await _pass(tester);
      await tester.binding.handlePopRoute();
      t.apply(const ChatUpdate());
      await _pass(tester);
      await _pass(tester);
      expect(_browser, findsNothing);
      expect(tester.takeException(), isNull);
    }, variant: desktop);

    testWidgets("closing the last tab goes back to the chat", (tester) async {
      await _open(tester, _phone);
      await _tap(tester, _show);
      expect(_browser, findsOneWidget);
      await _tap(tester, _close("Cloud"));
      expect(_browser, findsNothing);
      expect(find.byType(ChatPane), findsOneWidget);
    });
  });

  testWidgets("the same tabs show as the window gets narrower and wider", (
    tester,
  ) async {
    await _open(tester, _wide);
    await _link(tester, "one file");
    await _link(tester, "the notes");

    _resize(tester, _middle);
    await _pass(tester);
    expect(find.byType(ChatPane), findsNothing);
    expect(_names(tester), ["a.txt", "notes"]);

    _resize(tester, _phone);
    await _pass(tester);
    expect(find.byType(ChatsList), findsNothing);
    expect(_names(tester), ["a.txt", "notes"]);
    await _tap(tester, find.byTooltip("Chat"));
    expect(find.byType(ChatPane), findsOneWidget);
    await _tap(tester, _show);

    _resize(tester, _wide);
    await _pass(tester);
    await _pass(tester);
    expect(find.byType(ChatsList), findsOneWidget);
    expect(find.byType(ChatPane), findsOneWidget);
    expect(_browser, findsOneWidget);
    expect(_names(tester), ["a.txt", "notes"]);
    expect(tester.takeException(), isNull);
  });

  group("On a computer, the panel takes the focus", () {
    bool composes(WidgetTester tester) =>
        tester.state<ComposerState>(find.byType(Composer)).focusNode.hasFocus;

    final message = find.descendant(
      of: find.byType(Composer),
      matching: find.byType(EditableText),
    );

    Future<void> escape(WidgetTester tester) async {
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await _pass(tester);
    }

    for (final window in [_middle, _phone]) {
      testWidgets("over the chat, so that Escape after a link hides it at "
          "${window.width}", (tester) async {
        await _open(tester, window);
        await _link(tester, "one file");
        expect(find.byType(ChatPane), findsNothing);
        await escape(tester);
        expect(_browser, findsNothing);
        expect(find.byType(ChatPane), findsOneWidget);

        await _tap(tester, _show);
        await _tap(tester, find.byTooltip("New tab"));
        await _tap(tester, _close("Cloud"));
        expect(_names(tester), ["a.txt"]);
        await escape(tester);
        expect(_browser, findsNothing);
        expect(find.byType(ChatPane), findsOneWidget);
      }, variant: desktop);
    }

    testWidgets("beside the chat, from the message box, and Escape gives it "
        "back", (tester) async {
      await _open(tester, _wide);
      await _tap(tester, message);
      expect(composes(tester), isTrue);
      await _link(tester, "one file");
      expect(composes(tester), isFalse);
      await escape(tester);
      expect(composes(tester), isTrue);
      expect(_browser, findsOneWidget);
    }, variant: desktop);

    testWidgets("as a narrower window puts it over the chat", (tester) async {
      await _open(tester, _wide);
      await _link(tester, "one file");
      await escape(tester);
      expect(composes(tester), isTrue);
      _resize(tester, _middle);
      await _pass(tester);
      await escape(tester);
      expect(_browser, findsNothing);
      expect(find.byType(ChatPane), findsOneWidget);
    }, variant: desktop);

    testWidgets("but not as another chat shows its own", (tester) async {
      final t = await _open(tester, _wide);
      await _link(tester, "one file");
      await _tap(tester, find.widgetWithText(ChatTile, "Plan a trip"));
      t.apply(const ChatUpdate(chat: _other));
      await _pass(tester);
      await _tap(tester, message);
      expect(composes(tester), isTrue);
      // By itself, as a click elsewhere takes the focus from the box.
      t.openChat([userBlock("u", "Save my notes"), _reply]);
      await _pass(tester);
      expect(_browser, findsOneWidget);
      expect(composes(tester), isTrue);
    }, variant: desktop);

    testWidgets("but not from a file's text being edited", (tester) async {
      final t = await _open(tester, _wide);
      await _link(tester, "one file");
      await _edit(tester, t);
      for (final window in [_middle, _phone, _wide]) {
        _resize(tester, window);
        await _pass(tester);
        final text = tester.widget<FileText>(find.byType(FileText));
        expect(text.edit.focus.hasFocus, isTrue, reason: "$window");
      }
    }, variant: desktop);
  });

  group("At the limits", () {
    const over = Size(1099, 800);
    const beside = Size(1100, 800);
    const page = Size(759, 800);
    const cover = Size(760, 800);

    testWidgets("the panel is beside the chat from 1100", (tester) async {
      await _open(tester, over);
      await _link(tester, "one file");
      for (final window in [over, beside, over]) {
        _resize(tester, window);
        await _pass(tester);
        expect(_browser, findsOneWidget, reason: "$window");
        expect(
          find.byType(ChatPane),
          window == beside ? findsOneWidget : findsNothing,
          reason: "$window",
        );
      }
    });

    testWidgets("the panel is a page until 760", (tester) async {
      await _open(tester, page);
      await _link(tester, "one file");
      for (final window in [page, cover, page]) {
        _resize(tester, window);
        await _pass(tester);
        await _pass(tester);
        expect(_browser, findsOneWidget, reason: "$window");
        expect(
          find.byType(ChatsList),
          window == cover ? findsOneWidget : findsNothing,
          reason: "$window",
        );
      }
      expect(tester.takeException(), isNull);
    });

    testWidgets("a hidden panel stays hidden across them, its tab kept", (
      tester,
    ) async {
      await _open(tester, beside);
      await _link(tester, "one file");
      await _tap(tester, _hide);
      for (final window in [over, beside, over, cover]) {
        _resize(tester, window);
        await _pass(tester);
        expect(_browser, findsNothing, reason: "$window");
        expect(find.byType(ChatPane), findsOneWidget, reason: "$window");
        expect(find.text("1 tab"), findsOneWidget, reason: "$window");
      }

      // With nothing open over it, a phone shows the chats.
      _resize(tester, page);
      await _pass(tester);
      expect(_browser, findsNothing);
      expect(find.byType(ChatsList), findsOneWidget);
      _resize(tester, cover);
      await _pass(tester);
      expect(find.byType(ChatPane), findsOneWidget);
      await _tap(tester, _show);
      expect(_names(tester), ["a.txt"]);
      expect(tester.takeException(), isNull);
    });
  });

  group("An edit in a tab", () {
    final ways = <String, Future<void> Function(WidgetTester)>{
      "closing its tab": (tester) => _tap(tester, _close("a.txt")),
      "choosing another tab": (tester) => _tap(tester, _tab("notes")),
      "a new tab": (tester) => _tap(tester, find.byTooltip("New tab")),
      "a link": (tester) => _link(tester, "another"),
      "hiding the tabs": (tester) => _tap(tester, _hide),
      "opening another chat": (tester) =>
          _tap(tester, find.widgetWithText(ChatTile, "Plan a trip")),
      "opening Files": (tester) => _tap(tester, find.byTooltip("Files")),
      "a new chat from the chat's menu": (tester) async {
        await _tap(tester, find.byTooltip("Chat actions"));
        await _tap(tester, find.text("New chat on this home"));
      },
      "a new chat from a reply": (tester) async {
        await _tap(tester, find.byTooltip("More for this reply"));
        await _tap(tester, find.text("New chat from here"));
      },
    };
    for (final MapEntry(key: what, value: way) in ways.entries) {
      testWidgets("is asked about before $what", (tester) async {
        final t = await _open(tester, _wide);
        await _link(tester, "the notes");
        await _link(tester, "one file");
        await _edit(tester, t);
        t.dispatched.clear();

        await way(tester);
        expect(_asks, findsOneWidget);
        await _tap(tester, find.text("Keep editing"));
        expect(find.text("two"), findsOneWidget);
        expect(_names(tester), ["notes", "a.txt"]);
        expect(tester.widget<TabBar>(_strip).controller!.index, 1);
        expect(t.dispatched.whereType<OpenChatIntent>(), isEmpty);
        expect(t.dispatched.whereType<ForkIntent>(), isEmpty);

        await way(tester);
        await _tap(tester, find.text("Discard"));
        expect(find.text("two"), findsNothing);
        expect(editsOf(t.store).editing, isFalse);
        expect(_asks, findsNothing);
      });
    }

    testWidgets("goes on as the window narrows to a phone's and widens", (
      tester,
    ) async {
      final t = await _open(tester, _wide);
      await _link(tester, "one file");
      await _edit(tester, t);
      for (final window in [_middle, _phone, _middle, _wide, _phone]) {
        _resize(tester, window);
        await _pass(tester);
        expect(find.text("two"), findsOneWidget, reason: "$window");
        expect(tester.takeException(), isNull, reason: "$window");
      }

      // Once it ends, a phone shows the panel as its page.
      await _tap(tester, find.text("Cancel"));
      await _tap(tester, find.text("Discard"));
      expect(_names(tester), ["a.txt"]);
      await _tap(tester, find.byTooltip("Chat"));
      expect(find.byTooltip("Chats"), findsOneWidget);
    });

    final leaves = <String, Future<void> Function(WidgetTester)>{
      "Chat": (tester) => _tap(tester, find.byTooltip("Chat")),
      "the system's back": (tester) async {
        await tester.binding.handlePopRoute();
        await _pass(tester);
      },
      "closing its tab, the last": (tester) => _tap(tester, _close("a.txt")),
    };
    for (final MapEntry(key: what, value: leave) in leaves.entries) {
      testWidgets("gives way to its chat by $what in a window made a phone's", (
        tester,
      ) async {
        final t = await _open(tester, _wide);
        await _link(tester, "one file");
        await _edit(tester, t);
        _resize(tester, _phone);
        await _pass(tester);

        await leave(tester);
        await _tap(tester, find.text("Discard"));
        expect(_browser, findsNothing);
        expect(find.byType(ChatPane), findsOneWidget);
        await _tap(tester, find.byTooltip("Chats"));
        expect(find.byType(ChatsList), findsOneWidget);
        expect(find.byType(ChatPane), findsNothing);
      });
    }

    testWidgets("goes on in a phone's page as the window widens", (
      tester,
    ) async {
      final t = await _open(tester, _phone);
      await _link(tester, "one file");
      await _edit(tester, t);
      _resize(tester, _wide);
      await _pass(tester);
      expect(find.text("two"), findsOneWidget);

      await _tap(tester, find.text("Cancel"));
      await _tap(tester, find.text("Discard"));
      await _pass(tester);
      expect(find.byType(ChatsList), findsOneWidget);
      expect(find.byType(ChatPane), findsOneWidget);
      expect(_names(tester), ["a.txt"]);
      expect(tester.takeException(), isNull);
    });

    testWidgets("is asked about by a phone's back", (tester) async {
      final t = await _open(tester, _phone);
      await _link(tester, "one file");
      await _edit(tester, t);
      await tester.binding.handlePopRoute();
      await _pass(tester);
      expect(_asks, findsOneWidget);
      await _tap(tester, find.text("Discard"));
      expect(_browser, findsNothing);
      expect(find.byType(ChatPane), findsOneWidget);
    });

    testWidgets("outlives its chat's deletion on another device", (
      tester,
    ) async {
      final t = await _open(tester, _wide);
      await _link(tester, "one file");
      await _edit(tester, t);
      t.apply(ChatsUpdate(chats: [chatSummary("b", "Plan a trip")]));
      t.apply(const ChatUpdate());
      await _pass(tester);
      expect(find.text("two"), findsOneWidget);

      await _tap(tester, find.text("Cancel"));
      await _tap(tester, find.text("Discard"));
      expect(_browser, findsNothing);
    });
  });

  group("The folder shown is listed again", () {
    const again = ListFilesIntent(home: "cloud", path: "notes");

    void call(
      TestStore t,
      String name,
      ToolStatus status, {
      String key = "c",
      List<String>? keys,
    }) => t.apply(
      BlocksUpdate(
        chat: "a",
        keys: keys ?? ["u", "r", "c", if (key != "c") key],
        blocks: [
          Block(
            key: key,
            at: 3,
            content: ToolCallBlockContent(
              node: "n-$key",
              name: name,
              title: const ToolTitle(action: "Worked"),
              input: "{}",
              status: status,
              output: const [],
              effects: const [],
              watch: false,
            ),
          ),
        ],
      ),
    );

    for (final name in [
      "write",
      "edit",
      "shell",
      "save_attachment",
      "save_cloud_file",
    ]) {
      testWidgets("once as a call of $name ends", (tester) async {
        final t = await _open(tester, _wide);
        await _link(tester, "the notes");
        t.dispatched.clear();
        call(t, name, ToolStatus.running);
        await tester.pump();
        expect(t.dispatched, isEmpty);
        call(t, name, ToolStatus.done);
        call(t, name, ToolStatus.done);
        await tester.pump();
        expect(t.dispatched, [again]);
      });
    }

    testWidgets("once as two calls end together", (tester) async {
      final t = await _open(tester, _wide);
      await _link(tester, "the notes");
      call(t, "write", ToolStatus.running);
      call(t, "edit", ToolStatus.running, key: "d");
      await tester.pump();
      t.dispatched.clear();
      call(t, "write", ToolStatus.done);
      call(t, "edit", ToolStatus.done, key: "d");
      await tester.pump();
      expect(t.dispatched, [again]);
    });

    testWidgets("as one fails, and under a file, which isn't read again", (
      tester,
    ) async {
      final t = await _open(tester, _wide);
      await _link(tester, "one file");
      t.dispatched.clear();
      call(t, "write", ToolStatus.running);
      call(t, "write", ToolStatus.failed);
      await tester.pump();
      expect(t.dispatched, [again]);
    });

    testWidgets("but not for a call that changes no files, nor as the chat's "
        "blocks first come", (tester) async {
      final t = await _open(tester, _wide);
      await _link(tester, "the notes");
      t.dispatched.clear();
      call(t, "read", ToolStatus.done);
      await tester.pump();
      expect(t.dispatched, isEmpty);

      t.store.blocks.clear();
      call(t, "write", ToolStatus.done, keys: const ["c"]);
      await tester.pump();
      expect(t.dispatched, isEmpty);
    });
  });

  testWidgets("Files over the panel has the home's place to itself, and the "
      "panel reads its own again after", (tester) async {
    final t = await _open(tester, _wide);
    await _link(tester, "one file");
    await _tap(tester, find.byTooltip("Files"));
    expect(_browser, findsOneWidget);
    expect(tester.widget<FilesPage>(_browser).inside, isFalse);
    expect(_names(tester), ["a.txt"]);

    t.dispatched.clear();
    await _tap(tester, find.byTooltip("Close"));
    expect(tester.widget<FilesPage>(_browser).inside, isTrue);
    expect(t.dispatched, const [
      ListFilesIntent(home: "cloud", path: "notes"),
      ReadFileIntent(home: "cloud", path: "notes/a.txt"),
    ]);
  });

  testWidgets("the chat's deletion takes its panel away", (tester) async {
    final t = await _open(tester, _wide);
    await _link(tester, "one file");
    t.apply(ChatsUpdate(chats: [chatSummary("b", "Plan a trip")]));
    t.apply(const ChatUpdate());
    await _pass(tester);
    expect(_browser, findsNothing);
    expect(tabPanelsOf(t.store).of("a").tabs, isEmpty);
  });
}

const _other = ChatView(
  id: "b",
  home: "cloud",
  title: "Plan a trip",
  run: RunView.idle,
  modelQuiet: false,
  pending: false,
  held: true,
  browser: false,
);
