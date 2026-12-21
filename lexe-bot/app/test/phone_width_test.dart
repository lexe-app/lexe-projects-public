// A routine's row and a chat's header on a phone 402 wide, in the app's
// font. Apart from the other tests, as the app's font, once loaded, stays.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatView,
        CronScheduleView,
        DeleteRoutineIntent,
        RoutineView,
        RoutinesUpdate,
        RunRoutineIntent,
        RunView;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter/services.dart' show FontLoader, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatHeader;
import 'package:lexe_bot/route/routines.dart' show RoutinesPage;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxTheme;

import 'fixtures.dart';

/// A phone 402 wide, as a 6.3-inch iPhone, in the app's font.
Future<void> phone(WidgetTester tester) async {
  // The test font's letters are each a square, wider than the app's.
  final inter = FontLoader(Fonts.inter)
    ..addFont(rootBundle.load("fonts/InterVariable.ttf"));
  await inter.load();
  tester.view.physicalSize = const Size(402, 874);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
}

/// The paragraph that shows `text`.
RenderParagraph paragraph(WidgetTester tester, String text) =>
    tester.renderObject<RenderParagraph>(find.text(text));

/// How many lines `text` takes.
int lines(WidgetTester tester, String text) => paragraph(tester, text)
    .getBoxesForSelection(
      TextSelection(baseOffset: 0, extentOffset: text.length),
    )
    .map((box) => box.top)
    .toSet()
    .length;

void main() {
  testWidgets("a routine's row keeps its title whole on two lines, with its "
      "switch and a menu that runs or deletes it", (tester) async {
    await phone(tester);
    const title = "Tidy my Downloads folder every Friday evening";
    final t = TestStore()..signIn();
    t.apply(
      const RoutinesUpdate(
        routines: [
          RoutineView(
            id: "r",
            home: "cloud",
            schedule: CronScheduleView(expr: "0 17 * * 5", tz: "UTC"),
            prompt: "Sort my Downloads into folders",
            name: title,
            enabled: true,
            done: false,
            auto: true,
            pending: false,
            running: false,
            waitsForDevice: false,
          ),
        ],
      ),
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: LxTheme.light(),
        home: RoutinesPage(store: t.store, onChat: (_) {}),
      ),
    );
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
}
