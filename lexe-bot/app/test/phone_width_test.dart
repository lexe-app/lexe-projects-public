// Phone layouts in the app's font. These tests live apart from the others
// because the font stays loaded.

import 'dart:ui' show BoxHeightStyle;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatView,
        CronScheduleView,
        DeleteRoutineIntent,
        FreshRoutineChatView,
        PrivacyLevelView,
        RoutineView,
        RoutinesUpdate,
        RunRoutineIntent,
        RunView;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show FontLoader, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatHeader, NewChatWelcome;
import 'package:lexe_bot/route/routines.dart' show RoutinesPage;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxTheme, Space;

import 'feedback_test.dart' show field, invitation, pumpForm, tapAndSettle;
import 'fixtures.dart';

/// A phone in the app's font, sized like a 6.3-inch iPhone by default.
Future<void> phone(
  WidgetTester tester, {
  Size size = const Size(402, 874),
}) async {
  // The test font's letters are each a square, wider than the app's.
  final inter = FontLoader(Fonts.inter)
    ..addFont(rootBundle.load("fonts/InterVariable.ttf"));
  await inter.load();
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

/// The paragraph that shows `text`.
RenderParagraph paragraph(WidgetTester tester, String text) =>
    tester.renderObject<RenderParagraph>(find.text(text));

/// Where the middle of `text`'s first line is, down the screen.
double firstLine(WidgetTester tester, String text) {
  final shown = paragraph(tester, text);
  final line = shown
      .getBoxesForSelection(
        const TextSelection(baseOffset: 0, extentOffset: 1),
        boxHeightStyle: BoxHeightStyle.max,
      )
      .single;
  return shown.localToGlobal(Offset(0, (line.top + line.bottom) / 2)).dy;
}

/// A routine every Friday at 5 PM, named `name`.
RoutineView routine(String id, String name) => RoutineView(
  id: id,
  home: "cloud",
  schedule: const CronScheduleView(expr: "0 17 * * 5", tz: "UTC"),
  prompt: "Sort my Downloads into folders",
  name: name,
  posts: const FreshRoutineChatView(),
  chatDeleted: false,
  enabled: true,
  done: false,
  auto: true,
  pending: false,
  running: false,
  waitsForDevice: false,
);

/// The routines page showing `routines`.
Future<TestStore> routinesPage(
  WidgetTester tester,
  List<RoutineView> routines,
) async {
  final t = TestStore()..signIn();
  t.apply(RoutinesUpdate(routines: routines));
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: RoutinesPage(store: t.store, onChat: (_) {}),
    ),
  );
  return t;
}

/// How many lines `text` takes.
int lines(WidgetTester tester, String text) => paragraph(tester, text)
    .getBoxesForSelection(
      TextSelection(baseOffset: 0, extentOffset: text.length),
    )
    .map((box) => box.top)
    .toSet()
    .length;

void main() {
  testWidgets(
    "wrapped suggestions use the new chat lead's line height",
    (tester) async {
      await phone(tester, size: const Size(390, 844));
      final t = TestStore()..signIn();
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(body: NewChatWelcome(store: t.store)),
        ),
      );

      double lineSpacing(String text) {
        final boxes = paragraph(tester, text).getBoxesForSelection(
          TextSelection(baseOffset: 0, extentOffset: text.length),
        );
        final bottoms = boxes.map((box) => box.bottom).toSet().toList();
        expect(bottoms, hasLength(2));
        return bottoms.last - bottoms.first;
      }

      const lead =
          "Ask about anything. Only you can read your chats and files.";
      final [bloodTest, jobOffer, mood] = suggestions;
      final spacing = lineSpacing(lead);
      expect(lineSpacing(bloodTest), closeTo(spacing, 1));
      expect(lineSpacing(jobOffer), closeTo(spacing, 1));
      expect(lines(tester, mood), 1);
      final oneLineButton = find.widgetWithText(OutlinedButton, mood);
      expect(tester.getSize(oneLineButton).height, Space.buttonHeight);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  testWidgets("a routine's row keeps its title whole on two lines, with its "
      "switch and a menu that runs or deletes it", (tester) async {
    await phone(tester);
    const title = "Tidy my Downloads folder every Friday evening";
    final t = await routinesPage(tester, [routine("r", title)]);
    expect(lines(tester, title), 2);
    expect(paragraph(tester, title).didExceedMaxLines, isFalse);
    // The lines under the title pass under the switch, to the row's end.
    expect(
      tester.getRect(find.textContaining("Every Friday at")).right,
      greaterThan(tester.getRect(find.byType(Switch)).left),
    );
    expect(find.text("On"), findsNothing);
    expect(find.widgetWithIcon(IconButton, LxIcons.run), findsNothing);

    Future<void> choose(String action) async {
      await tester.tap(find.byTooltip("Routine actions"));
      await tester.pumpAndSettle();
      expect(find.text("Run now"), findsOne);
      expect(find.text("Delete"), findsOne);
      await tester.tap(find.text(action));
      await tester.pumpAndSettle();
    }

    await choose("Run now");
    expect(t.dispatched, [const RunRoutineIntent(id: "r")]);
    await choose("Delete");
    expect(find.text("Delete this routine?"), findsOne);
    await tester.tap(find.widgetWithText(FilledButton, "Delete"));
    await tester.pumpAndSettle();
    expect(t.dispatched.last, const DeleteRoutineIntent(id: "r"));
  });

  testWidgets("a routine's icon, switch and menu sit on its title's first "
      "line, whether or not the title wraps", (tester) async {
    await phone(tester);
    const wraps = "Tidy my Downloads folder every Friday evening";
    const fits = "Water the plants";
    await routinesPage(tester, [routine("a", wraps), routine("b", fits)]);
    expect(lines(tester, wraps), 2);
    expect(lines(tester, fits), 1);
    for (final title in [wraps, fits]) {
      final row = find.ancestor(
        of: find.text(title),
        matching: find.byType(ListTile),
      );
      double middle(Finder finder) =>
          tester.getCenter(find.descendant(of: row, matching: finder)).dy;
      // A quarter of a logical pixel is less than a pixel of a phone's
      // screen, so no one sees it.
      final onLine = moreOrLessEquals(firstLine(tester, title), epsilon: 0.25);
      expect(middle(find.byIcon(LxIcons.routines)), onLine);
      expect(middle(find.byType(Switch)), onLine);
      expect(middle(find.byTooltip("Routine actions")), onLine);
    }
  });

  testWidgets("a chat's header shows its browser and desktop as icons, "
      "leaving its title whole", (tester) async {
    await phone(tester);
    final t = TestStore()..signIn();
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: Scaffold(
          body: ChatHeader(
            store: t.store,
            chat: const ChatView(
              id: "porto",
              home: "cloud",
              title: "Weekend in Porto",
              run: RunView.idle,
              modelQuiet: false,
              pending: false,
              held: true,
              browser: true,
            ),
            // The phone's way back to the chats.
            leading: IconButton(onPressed: () {}, icon: Icon(LxIcons.back)),
          ),
        ),
      ),
    );
    expect(find.text("Browser"), findsNothing);
    expect(find.text("Desktop"), findsNothing);
    expect(find.byTooltip("Browser"), findsOne);
    expect(find.byTooltip("Desktop"), findsOne);
    expect(find.bySemanticsLabel("See the agent's browser"), findsOne);
    expect(paragraph(tester, "Weekend in Porto").didExceedMaxLines, isFalse);
  });

  testWidgets(
    "the 320-point Cloud header fits Three days in Lisbon",
    (tester) async {
      await phone(tester, size: const Size(320, 640));
      final t = TestStore()..signIn();
      const title = "Three days in Lisbon";
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: ChatHeader(
              store: t.store,
              chat: const ChatView(
                id: "lisbon",
                home: "cloud",
                title: title,
                level: PrivacyLevelView.tee,
                run: RunView.idle,
                modelQuiet: false,
                pending: false,
                held: true,
                browser: false,
              ),
              leading: IconButton(
                tooltip: "Chats",
                onPressed: () {},
                icon: Icon(LxIcons.back),
              ),
            ),
          ),
        ),
      );
      expect(lines(tester, title), 2);
      expect(paragraph(tester, title).didExceedMaxLines, isFalse);
      for (final label in ["Rename chat", "Chat actions", "Show tabs"]) {
        final action = find.byTooltip(label);
        expect(tester.getSize(action).width, greaterThanOrEqualTo(44));
        expect(action.hitTestable(), findsOne);
      }
      // Desktop is in the menu, to leave the title its room.
      expect(find.byTooltip("Desktop"), findsNothing);
      await tester.tap(find.byTooltip("Chat actions"));
      await tester.pumpAndSettle();
      expect(find.text("Desktop").hitTestable(), findsOne);
      expect(tester.takeException(), isNull);
    },
    variant: const TargetPlatformVariant({
      TargetPlatform.iOS,
      TargetPlatform.android,
    }),
  );

  testWidgets(
    "the feedback invitation wraps on a narrow phone with the keyboard open",
    (tester) async {
      await phone(tester, size: const Size(320, 640));
      final t = await pumpForm(tester, []);
      await tester.showKeyboard(field);
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();

      // The simulated keyboard supplies an inset only.
      final keyboardTop =
          (tester.view.physicalSize.height - tester.view.viewInsets.bottom) /
          tester.view.devicePixelRatio;
      final hint = find.text(invitation);
      final scrollView = find.ancestor(
        of: hint,
        matching: find.byType(SingleChildScrollView),
      );
      final hintBounds = tester.getRect(hint);
      expect(tester.getRect(scrollView).intersect(hintBounds), hintBounds);
      expect(hintBounds.bottom, lessThanOrEqualTo(keyboardTop));
      expect(paragraph(tester, invitation).didExceedMaxLines, isFalse);
      expect(lines(tester, invitation), greaterThan(1));
      expect(tester.takeException(), isNull);

      await tester.enterText(field, "I had to open two menus.");
      await tester.pumpAndSettle();
      final send = find.widgetWithText(FilledButton, "Send feedback");
      expect(tester.getBottomLeft(send).dy, lessThanOrEqualTo(keyboardTop));
      expect(send.hitTestable(), findsOne);
      await tapAndSettle(tester, send);
      expect(t.sentFeedback.single.chat, "a");
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );
}
