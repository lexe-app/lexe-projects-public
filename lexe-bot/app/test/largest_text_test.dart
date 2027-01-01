// What a phone's screens show at rest at the largest text size, in the app's
// font. The standard size keeps its layout.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/route/chat.dart' show ChatPane, NewChatWelcome;
import 'package:lexe_bot/route/files.dart' show FilesPage;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/block_list.dart' show BlockListView;
import 'package:lexe_bot/widget/blocks.dart' show ErrorCallout, formatBytes;
import 'package:lexe_bot/widget/credit_status.dart' show CreditLimit;
import 'package:lexe_bot/widget/homes.dart' show computerDeleted;
import 'package:lexe_bot/widget/payment.dart' show CreditButton;
import 'package:lexe_bot/widget/verified.dart' show HostFailedLine;

import 'composer_test.dart' show models, settingsNaming;
import 'credit_views.dart' show creditsView;
import 'credits_simple_test.dart' show creditSummary;
import 'files_test.dart' show withFiles;
import 'fixtures.dart';
import 'phone_width_test.dart' show phone;
import 'simple_credit_screens_test.dart'
    show linesOf, refillAt, spentComputer, spentNotice;
import 'verified_test.dart' as verified show failed, settings;
import 'welcome_test.dart' show opening, openingIn;

const largest = 3.12;

const phones = [
  (Size(390, 844), FakeViewPadding(top: 47, bottom: 34)),
  (Size(320, 568), FakeViewPadding(top: 20)),
  (Size(320, 568), FakeViewPadding(top: 47, bottom: 34)),
];

String named((Size, FakeViewPadding) phone) =>
    "${phone.$1.width} x ${phone.$1.height} with ${phone.$2.top} and "
    "${phone.$2.bottom} kept clear";

/// A phone of `size` with `safe` kept clear, showing text at `scale`.
Future<void> hold(
  WidgetTester tester,
  (Size, FakeViewPadding) held, {
  double scale = largest,
}) async {
  final (size, safe) = held;
  await phone(tester, size: size);
  tester.view.padding = safe;
  tester.view.viewPadding = safe;
  tester.platformDispatcher.textScaleFactorTestValue = scale;
  addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
}

const longName = "Quarterly figures for the board, second draft.csv";

const entries = [
  rs.FileEntryView(
    name: "notes",
    kind: rs.FileKind.dir,
    hidden: false,
    kept: false,
  ),
  rs.FileEntryView(
    name: "Photographs from the summer",
    kind: rs.FileKind.dir,
    hidden: false,
    kept: false,
  ),
  rs.FileEntryView(
    name: "archive.zip",
    kind: rs.FileKind.file,
    size: 5242880,
    hidden: false,
    kept: false,
  ),
  rs.FileEntryView(
    name: longName,
    kind: rs.FileKind.file,
    size: 1200,
    hidden: false,
    kept: false,
  ),
  rs.FileEntryView(
    name: "a.md",
    kind: rs.FileKind.file,
    size: 12,
    hidden: false,
    kept: false,
  ),
  rs.FileEntryView(
    name: "socket",
    kind: rs.FileKind.other,
    hidden: false,
    kept: false,
  ),
];

/// The Files page over `entries` on a home called `name`, one of two.
Future<void> openFiles(WidgetTester tester, {String name = "Cloud"}) async {
  final t = TestStore()..signIn();
  t.apply(
    rs.HomesUpdate(
      homes: [
        withFiles(homes.first, name: name, hasTrash: true, entries: entries),
        homes[1],
      ],
    ),
  );
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: FilesPage(store: t.store),
    ),
  );
  await tester.pumpAndSettle();
}

/// The paragraph that shows `text`, in `within` if given.
RenderParagraph paragraphOf(
  WidgetTester tester,
  String text, {
  Finder? within,
}) => tester.renderObject<RenderParagraph>(
  find.descendant(
    of: within == null
        ? find.text(text)
        : find.descendant(of: within, matching: find.text(text)),
    matching: find.byType(RichText),
  ),
);

/// Expects each finder's widget at its place.
void expectPlaces(WidgetTester tester, List<(Finder, Rect)> places) {
  for (final (part, rect) in places) {
    final at = tester.getRect(part);
    expect(at, rectMoreOrLessEquals(rect, epsilon: 0.1), reason: "$part");
  }
}

/// The end of a turn, by what it says and its button.
const (String, String, rs.TurnOutcome) noCredit = (
  "Credits ran out before this reply was done.",
  "See your credit",
  rs.NoCreditTurnOutcome(
    message: "Credits ran out before this reply was done.",
  ),
);
const (String, String, rs.TurnOutcome) failedTurn = (
  "Slack isn't connected on this computer.",
  "Try again",
  rs.FailedTurnOutcome(message: "Slack isn't connected on this computer."),
);

/// Chat `a`'s page, open on `blocks` with credit, while its turn is in `run`.
Future<TestStore> openChat(
  WidgetTester tester,
  List<rs.Block> blocks, {
  rs.RunView run = rs.RunView.idle,
}) async {
  final model = models.first;
  final t = TestStore()..signIn();
  t.apply(rs.SettingsUpdate(settings: settingsNaming(model.id)));
  t.apply(rs.HomesUpdate(homes: [cloudWith(homes.first.files)]));
  t.apply(const rs.ModelsUpdate(models: models));
  t.openChat(blocks);
  t.apply(
    rs.ChatUpdate(
      chat: rs.ChatView(
        id: "a",
        home: "cloud",
        title: "Look at my notes",
        run: run,
        modelQuiet: false,
        pending: false,
        held: true,
        browser: false,
        model: model.id,
      ),
    ),
  );
  t.store.credits.value = creditsView(
    null,
    summary: creditSummary(
      left: 15345,
      refill: rs.WeeklyCreditsRefill(at: refillAt),
    ),
  );
  await tester.pumpWidget(page(t));
  await tester.pumpAndSettle();
  return t;
}

/// The page of the chat that `t` has open, or of a new one.
Widget page(TestStore t) => MaterialApp(
  theme: LxTheme.light(),
  home: Scaffold(
    body: SafeArea(
      bottom: false,
      child: ChatPane(store: t.store, leading: const BackButton()),
    ),
  ),
);

/// The part of the screen that is clear of the safe areas.
Rect clear((Size, FakeViewPadding) held) => Rect.fromLTRB(
  0,
  held.$2.top,
  held.$1.width,
  held.$1.height - held.$2.bottom,
);

/// Expects all of `inner` inside `outer`.
void expectWithin(Rect inner, Rect outer, {String? reason}) {
  final at = "${reason ?? ""} $inner in $outer";
  expect(inner.top, greaterThanOrEqualTo(outer.top - 0.1), reason: at);
  expect(inner.bottom, lessThanOrEqualTo(outer.bottom + 0.1), reason: at);
  expect(inner.left, greaterThanOrEqualTo(outer.left - 0.1), reason: at);
  expect(inner.right, lessThanOrEqualTo(outer.right + 0.1), reason: at);
}

/// Expects `button` whole in `room`, with all of its label.
void expectWholeButton(WidgetTester tester, Finder button, Rect room) {
  expectWithin(tester.getRect(button), room, reason: "$button");
  final label = tester.renderObject<RenderParagraph>(
    find.descendant(of: button, matching: find.byType(RichText)).last,
  );
  expect(label.didExceedMaxLines, isFalse);
  for (final line in linesOf(label)) {
    expectWithin(line, tester.getRect(button));
  }
  expect(button.hitTestable(), findsOne);
}

/// An account with no credit left, which can buy some.
rs.CreditsView usedUp() {
  const why = rs.WhyOut.usedUp;
  return creditsView(
    why,
    summary: creditSummary(
      left: 0,
      standing: const rs.OutCreditsStanding(why: why),
      refill: rs.WeeklyCreditsRefill(at: refillAt),
      action: rs.CreditsAction.buyCredits,
    ),
  );
}

/// The first line in view of `text`, which scrolls by itself, once it has come
/// to rest. Expects only whole lines in view.
Future<int> restingLine(WidgetTester tester, Finder text) async {
  await tester.pumpAndSettle();
  final viewport = tester.getRect(
    find.ancestor(of: text, matching: find.byType(Scrollable)).first,
  );
  final lines = linesOf(tester.renderObject<RenderParagraph>(text));
  for (final line in lines) {
    final above = line.bottom <= viewport.top + 0.1;
    final below = line.top >= viewport.bottom - 0.1;
    if (above || below) continue;
    expect(line.top, greaterThanOrEqualTo(viewport.top - 0.1));
    expect(line.bottom, lessThanOrEqualTo(viewport.bottom + 0.1));
  }
  final first = lines.indexWhere((line) => line.top >= viewport.top - 0.1);
  // A line's box starts a fraction of a point into its line.
  expect(lines[first].top, moreOrLessEquals(viewport.top, epsilon: 0.5));
  return first;
}

/// Whether the new chat's page, which scrolls as a whole, paints the thumb of
/// a scrollbar.
bool showsThumb(WidgetTester tester) {
  final bars = find.descendant(
    of: find.byType(NewChatWelcome),
    matching: find.byWidgetPredicate(
      (widget) =>
          widget is CustomPaint && widget.foregroundPainter is ScrollbarPainter,
    ),
  );
  if (bars.evaluate().isEmpty) return false;
  final bar = tester.widget<CustomPaint>(bars.first).foregroundPainter!;
  final size = tester.getSize(bars.first);
  final thumb = (paints..rrect()) as Matcher;
  return thumb.matches((Canvas canvas) => bar.paint(canvas, size), {});
}

double messagesHeight(WidgetTester tester) =>
    tester.getSize(find.byType(BlockListView)).height;

void main() {
  const see = rs.CreditsAction.seePlan;
  for (final held in phones) {
    for (final (name, why, action, run, buttons) in const [
      (
        "used up",
        rs.WhyOut.usedUp,
        rs.CreditsAction.buyCredits,
        rs.RunView.idle,
        ["Buy credits"],
      ),
      ("ended", rs.WhyOut.ended, see, rs.RunView.idle, ["See plan"]),
      (
        "lapsed",
        rs.WhyOut.lapsed,
        rs.CreditsAction.reviewPayment,
        rs.RunView.idle,
        ["Review payment"],
      ),
      (
        "no email",
        rs.WhyOut.door,
        rs.CreditsAction.addEmail,
        rs.RunView.idle,
        ["Add email"],
      ),
      (
        "no action",
        rs.WhyOut.signIn,
        rs.CreditsAction.none,
        rs.RunView.idle,
        <String>[],
      ),
      (
        "running",
        rs.WhyOut.usedUp,
        rs.CreditsAction.buyCredits,
        rs.RunView.waitingApproval,
        ["Buy credits", "Stop"],
      ),
    ]) {
      testWidgets(
        "a chat with no credit ($name) shows its messages and whole buttons at "
        "${named(held)}",
        (tester) async {
          await hold(tester, held);
          final t = await openChat(tester, [
            userBlock("u", "Did Hatch reply to my work email?"),
          ], run: run);
          final credited = messagesHeight(tester);

          t.store.credits.value = creditsView(
            why,
            summary: creditSummary(
              left: 0,
              standing: rs.OutCreditsStanding(why: why),
              refill: rs.WeeklyCreditsRefill(at: refillAt),
              action: action,
            ),
          );
          await tester.pumpAndSettle();
          final limit = find.byType(CreditLimit);
          for (final label in buttons) {
            expectWholeButton(
              tester,
              find.widgetWithText(CreditButton, label),
              clear(held),
            );
          }

          // The reason shows whole lines, and its rest by scrolling.
          final reason = find
              .descendant(of: limit, matching: find.byType(RichText))
              .first;
          final viewport = tester.getRect(
            find.ancestor(of: reason, matching: find.byType(Scrollable)).first,
          );
          expectWithin(viewport, clear(held));
          final paragraph = tester.renderObject<RenderParagraph>(reason);
          expectWithin(linesOf(paragraph).first, viewport);
          for (final line in linesOf(paragraph)) {
            expect(
              line.bottom <= viewport.bottom + 0.1 ||
                  line.top >= viewport.bottom - 0.1,
              isTrue,
              reason: "$line in $viewport",
            );
          }
          if (buttons.length < 2) {
            expect(messagesHeight(tester), greaterThanOrEqualTo(credited));
          }
          expect(tester.takeException(), isNull);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }

    for (final action in const [see, rs.CreditsAction.none]) {
      testWidgets(
        "a chat on a spent cloud computer (${action.name}) keeps room for its "
        "messages at ${named(held)}",
        (tester) async {
          await hold(tester, held);
          final t = await openChat(tester, [
            userBlock("u", "Did Hatch reply to my work email?"),
          ]);
          final credited = messagesHeight(tester);
          t.store.credits.value = spentComputer(action);
          await tester.pumpAndSettle();
          if (action == see) {
            expectWholeButton(
              tester,
              find.widgetWithText(CreditButton, "See plan"),
              clear(held),
            );
          }
          // The button takes a little more than the balance leaves.
          expect(
            messagesHeight(tester),
            greaterThanOrEqualTo(action == see ? credited - 32 : credited),
          );
          expect(tester.takeException(), isNull);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }

    for (final (name, run, credits, words) in [
      ("used up", rs.RunView.idle, usedUp(), null),
      ("running", rs.RunView.waitingApproval, usedUp(), null),
      (
        "a spent cloud computer",
        rs.RunView.idle,
        spentComputer(see),
        spentNotice,
      ),
    ]) {
      testWidgets(
        "the reason in a chat ($name) comes to rest on whole lines at "
        "${named(held)}",
        (tester) async {
          await hold(tester, held);
          final t = await openChat(tester, [
            userBlock("u", "Did Hatch reply to my work email?"),
          ], run: run);
          t.store.credits.value = credits;
          await tester.pumpAndSettle();
          final text = words == null
              ? find
                    .descendant(
                      of: find.byType(CreditLimit),
                      matching: find.byType(RichText),
                    )
                    .first
              : find.descendant(
                  of: find.text(words),
                  matching: find.byType(RichText),
                );
          final scroll = find
              .ancestor(of: text, matching: find.byType(Scrollable))
              .first;
          final position = tester.state<ScrollableState>(scroll).position;
          expect(position.maxScrollExtent, greaterThan(0));
          final viewport = tester.getRect(scroll);

          Future<int> after(Future<void> Function() move) async {
            position.jumpTo(0);
            expect(await restingLine(tester, text), 0);
            await move();
            return restingLine(tester, text);
          }

          await after(() => tester.drag(scroll, const Offset(0, -20)));
          for (final drag in [36.0, 200.0]) {
            final line = await after(
              () => tester.drag(scroll, Offset(0, -drag)),
            );
            expect(line, greaterThan(0), reason: "a drag of $drag");
          }
          expect(
            await after(() => tester.fling(scroll, const Offset(0, -60), 900)),
            greaterThan(0),
          );

          // A wheel's turn, however small.
          final mouse = TestPointer(1, PointerDeviceKind.mouse)
            ..hover(viewport.center);
          for (final turn in [4.0, 40.0]) {
            final line = await after(
              () => tester.sendEventToBinding(mouse.scroll(Offset(0, turn))),
            );
            expect(line, 1, reason: "a wheel's turn of $turn");
          }

          for (final type in ScrollIncrementType.values) {
            final line = await after(() async {
              Actions.invoke(
                tester.element(text),
                ScrollIntent(direction: AxisDirection.down, type: type),
              );
            });
            expect(line, greaterThan(0), reason: "a key for a ${type.name}");
          }

          // Only an iPhone's scrollbar can be dragged, after a long press.
          if (defaultTargetPlatform == TargetPlatform.iOS) {
            final line = await after(() async {
              final thumb = await tester.startGesture(
                viewport.topRight + const Offset(-5, 10),
              );
              await tester.pump(const Duration(seconds: 1));
              await thumb.moveBy(const Offset(0, 5));
              await tester.pump();
              await thumb.up();
            });
            expect(line, greaterThan(0), reason: "a drag of the scrollbar");
          }

          // Short swipes reach each line in turn, down and back up.
          final last = await after(() async {
            position.jumpTo(position.maxScrollExtent);
          });
          for (var line = 1; line <= last; line++) {
            await tester.drag(scroll, const Offset(0, 36));
            expect(await restingLine(tester, text), last - line);
          }
          for (var line = 1; line <= last; line++) {
            await tester.drag(scroll, const Offset(0, -36));
            expect(await restingLine(tester, text), line);
          }

          expect(tester.takeException(), isNull);
        },
        variant: const TargetPlatformVariant({
          TargetPlatform.android,
          TargetPlatform.iOS,
        }),
      );
    }

    testWidgets(
      "a new chat with no credit shows its button whole at ${named(held)}",
      (tester) async {
        await hold(tester, held);
        final t = TestStore()..signIn();
        t.store.credits.value = usedUp();
        await tester.pumpWidget(page(t));
        await tester.pumpAndSettle();
        final button = find.widgetWithText(CreditButton, "Buy credits");
        expectWholeButton(tester, button, clear(held));
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );

    for (final (name, deleted, failed) in const [
      ("a deleted computer", true, false),
      ("a failed host", false, true),
      ("a deleted computer and a failed host", true, true),
    ]) {
      for (final scale in const [2.0, 2.5, largest]) {
        testWidgets(
          "a new chat with no credit and $name shows its button whole at "
          "${named(held)} and $scale text",
          (tester) async {
            await hold(tester, held, scale: scale);
            final t = TestStore()..signIn();
            if (deleted) {
              t.apply(
                rs.HomesUpdate(
                  homes: cloudIn(
                    rs.NoComputerHomeState(
                      deletedAt: refillAt,
                      next: rs.NextComputer.whenUsed,
                    ),
                  ),
                ),
              );
            }
            if (failed) t.apply(verified.settings(verified.failed));
            t.store.credits.value = usedUp();
            await tester.pumpWidget(page(t));
            await tester.pumpAndSettle();

            final limit = tester.widget<CreditLimit>(find.byType(CreditLimit));
            expect(limit.height, isNotNull);
            expectWholeButton(
              tester,
              find.widgetWithText(CreditButton, "Buy credits"),
              clear(held),
            );

            // Each line of the notes comes whole into view as the page scrolls
            // by less than a line, from beside the card.
            final welcome = find.byType(NewChatWelcome);
            final view = tester.getRect(welcome).intersect(clear(held));
            final notes = [
              if (deleted)
                paragraphOf(tester, computerDeleted(t.store.selectedHome!)!),
              if (failed)
                tester.renderObject<RenderParagraph>(
                  find
                      .descendant(
                        of: find.byType(HostFailedLine),
                        matching: find.byType(RichText),
                      )
                      .last,
                ),
            ];
            final unread = {
              for (final (i, note) in notes.indexed)
                for (var line = 0; line < linesOf(note).length; line++)
                  (i, line),
            };
            final scroll = tester.state<ScrollableState>(
              find
                  .descendant(of: welcome, matching: find.byType(Scrollable))
                  .first,
            );
            expect(showsThumb(tester), scroll.position.extentAfter > 0);
            while (true) {
              unread.removeWhere((at) {
                final line = linesOf(notes[at.$1])[at.$2];
                return line.top >= view.top - 0.1 &&
                    line.bottom <= view.bottom + 0.1;
              });
              if (scroll.position.extentAfter == 0) break;
              await tester.dragFrom(
                Offset(10, view.center.dy),
                const Offset(0, -40),
              );
              await tester.pumpAndSettle();
            }
            expect(unread, isEmpty);
            expect(tester.takeException(), isNull);
          },
          variant: TargetPlatformVariant.only(TargetPlatform.iOS),
        );
      }
    }

    testWidgets(
      "See your credit fits whole above the credit card at ${named(held)}",
      (tester) async {
        await hold(tester, held);
        final t = await openChat(tester, [
          userBlock("u", "Did Hatch reply to my work email?"),
          const rs.Block(
            key: "end",
            at: 3,
            content: rs.TurnEndBlockContent(
              outcome: rs.NoCreditTurnOutcome(
                message: "Credits ran out before this reply was done.",
              ),
            ),
          ),
        ]);
        t.store.credits.value = usedUp();
        await tester.pumpAndSettle();
        final button = find.widgetWithText(OutlinedButton, "See your credit");
        await tester.ensureVisible(button);
        await tester.pumpAndSettle();
        expectWholeButton(
          tester,
          button,
          tester.getRect(find.byType(BlockListView)),
        );
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );

    for (final name in const ["Cloud", "Work laptop", "Studio workstation"]) {
      for (final scale in const [1.0, largest]) {
        testWidgets("Files shows its title, its home $name and its actions at "
            "${named(held)} and $scale text", (tester) async {
          await hold(tester, held, scale: scale);
          await openFiles(tester, name: name);
          final title = paragraphOf(tester, "Files");
          expect(title.didExceedMaxLines, isFalse);
          final picker = find.byTooltip("Home");
          final shown = paragraphOf(tester, name, within: picker);
          final bar = tester.getRect(find.byType(AppBar));
          expectWithin(tester.getRect(picker), bar);
          // Only the standard header of a wider phone cuts a long name.
          if (shown.didExceedMaxLines) {
            expect((held.$1.width, scale), (390, 1));
            expect(name, isNot("Cloud"));
            expect(tester.getSize(picker).width, greaterThanOrEqualTo(80));
          }
          for (final label in ["Close", "More"]) {
            expect(find.byTooltip(label).hitTestable(), findsOne);
          }
          expect(
            tester.getRect(picker).overlaps(tester.getRect(find.text("Files"))),
            isFalse,
          );
          await tester.tap(picker);
          await tester.pumpAndSettle();
          expect(find.text("Work laptop").hitTestable(), findsWidgets);
          expect(tester.takeException(), isNull);
        }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
      }
    }

    for (final scale in const [1.0, largest]) {
      testWidgets(
        "each of a folder's rows shows its name at ${named(held)} and $scale "
        "text",
        (tester) async {
          await hold(tester, held, scale: scale);
          await openFiles(tester);
          for (final entry in entries) {
            final row = find.byKey(ValueKey(entry.name));
            await tester.scrollUntilVisible(
              row,
              100,
              scrollable: find.byType(Scrollable).first,
            );
            await tester.pumpAndSettle();
            final name = paragraphOf(tester, entry.name, within: row);
            final lines = linesOf(name);
            expect(name.size.width, greaterThanOrEqualTo(60));
            expect(lines.length, lessThanOrEqualTo(scale == 1 ? 1 : 2));
            // Short names show whole.
            if (entry.name.length <= 11) {
              expect(name.didExceedMaxLines, isFalse, reason: entry.name);
            }
            final at = name.localToGlobal(Offset.zero) & name.size;
            if (entry.size case final size?) {
              final detail = paragraphOf(
                tester,
                formatBytes(size),
                within: row,
              );
              final beside = detail.localToGlobal(Offset.zero) & detail.size;
              expect(beside.overlaps(at), isFalse);
              expect(detail.didExceedMaxLines, isFalse);
              expectWithin(beside, tester.getRect(row));
            }
          }
          expect(tester.takeException(), isNull);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }

    testWidgets(
      "a first chat's opening ends the screen between lines at ${named(held)}",
      (tester) async {
        await hold(tester, held);
        final t = TestStore()..signIn();
        t.store.credits.value = creditsView(null, summary: creditSummary());
        t.apply(rs.HomesUpdate(homes: openingIn()));
        await tester.pumpWidget(page(t));
        await tester.pumpAndSettle();
        final welcome = tester.getRect(find.byType(NewChatWelcome));
        final texts = find.descendant(
          of: find.byType(NewChatWelcome),
          matching: find.byType(RichText),
        );
        for (final text in tester.renderObjectList<RenderParagraph>(texts)) {
          for (final line in linesOf(text)) {
            expect(
              line.bottom <= welcome.bottom + 0.1 ||
                  line.top >= welcome.bottom - 0.1,
              isTrue,
              reason: "${text.text.toPlainText()}: $line in $welcome",
            );
          }
        }
        expect(
          linesOf(paragraphOf(tester, opening.paragraphs.last)).first.top,
          greaterThan(welcome.top),
        );

        // Its last line is a scroll away, which a scrollbar says.
        expect(showsThumb(tester), isTrue);
        await tester.drag(find.byType(NewChatWelcome), const Offset(0, -10000));
        await tester.pumpAndSettle();
        final end = tester.renderObjectList<RenderParagraph>(texts).last;
        expectWithin(linesOf(end).last, welcome);
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );

    testWidgets(
      "a new chat's welcome shows a scrollbar at ${named(held)}",
      (tester) async {
        await hold(tester, held);
        final t = TestStore()..signIn();
        t.store.credits.value = creditsView(null, summary: creditSummary());
        await tester.pumpWidget(page(t));
        await tester.pumpAndSettle();
        expect(showsThumb(tester), isTrue);
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );

    for (final scale in const [1.0, largest]) {
      for (final (message, label, outcome) in const [noCredit, failedTurn]) {
        testWidgets("$label is beside its message only where that has room, at "
            "${named(held)} and $scale text", (tester) async {
          await hold(tester, held, scale: scale);
          await openChat(tester, [
            userBlock("u", "Tidy up"),
            rs.Block(
              key: "end",
              at: 3,
              content: rs.TurnEndBlockContent(outcome: outcome),
            ),
          ]);
          final button = find.widgetWithText(OutlinedButton, label);
          await tester.ensureVisible(button);
          await tester.pumpAndSettle();
          final words = paragraphOf(tester, message);
          final at = tester.getRect(find.text(message));
          final beside = tester.getRect(button).top < at.bottom;
          final count = message.split(" ").length;
          if (beside) {
            expect(
              at.width,
              greaterThanOrEqualTo(
                words.getMaxIntrinsicWidth(double.infinity) / count * 3,
              ),
            );
          } else {
            expect(tester.getRect(button).top, greaterThanOrEqualTo(at.bottom));
          }
          expect(beside, held.$1.width == 390 && scale == 1);
          expect(button.hitTestable(), findsOne);
          expect(tester.takeException(), isNull);
        }, variant: TargetPlatformVariant.only(TargetPlatform.iOS));
      }
    }
  }

  // A new chat in standard text, where all of it fits.
  for (final (platform, held, places) in const [
    (
      TargetPlatform.iOS,
      (Size(390, 844), FakeViewPadding(top: 47, bottom: 34)),
      (
        Rect.fromLTRB(84.3, 224.4, 305.7, 252.4),
        Rect.fromLTRB(32, 239.5, 238.9, 262.5),
        Rect.fromLTRB(32, 517.5, 213.6, 561.5),
      ),
    ),
    (
      TargetPlatform.macOS,
      (Size(1200, 800), FakeViewPadding.zero),
      (
        Rect.fromLTRB(489.3, 227, 710.7, 255),
        Rect.fromLTRB(340, 223, 546.9, 246),
        Rect.fromLTRB(340, 469, 521.6, 505),
      ),
    ),
  ]) {
    testWidgets(
      "a new chat that fits shows no scrollbar at ${named(held)}",
      (tester) async {
        await hold(tester, held, scale: 1);
        final (heading, words, chooser) = places;
        final t = TestStore()..signIn();
        t.store.credits.value = creditsView(null, summary: creditSummary());
        await tester.pumpWidget(page(t));
        await tester.pumpAndSettle();
        expectPlaces(tester, [(find.text("What should we do?"), heading)]);
        expect(showsThumb(tester), isFalse);

        t.apply(rs.HomesUpdate(homes: openingIn()));
        await tester.pumpAndSettle();
        expectPlaces(tester, [
          (find.text(opening.paragraphs.first), words),
          (find.byTooltip("Where new chats run"), chooser),
        ]);
        expect(showsThumb(tester), isFalse);
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(platform),
    );
  }

  // Where standard text puts these.
  for (final held in phones.take(2)) {
    final small = held.$1.width < 390;
    testWidgets(
      "standard text keeps its layout at ${named(held)}",
      (tester) async {
        await hold(tester, held, scale: 1);
        const why = rs.WhyOut.usedUp;
        final out = creditsView(
          why,
          summary: creditSummary(
            left: 0,
            standing: const rs.OutCreditsStanding(why: why),
            action: rs.CreditsAction.buyCredits,
          ),
        );
        final (message, label, outcome) = noCredit;
        final t = await openChat(tester, [
          userBlock("u", "Tidy up"),
          rs.Block(
            key: "end",
            at: 3,
            content: rs.TurnEndBlockContent(outcome: outcome),
          ),
        ]);
        t.store.credits.value = out;
        await tester.pumpAndSettle();
        expectPlaces(tester, [
          (
            find.byType(CreditLimit),
            small
                ? const Rect.fromLTRB(12, 434, 308, 556)
                : const Rect.fromLTRB(12, 676, 378, 798),
          ),
          (
            find.widgetWithText(CreditButton, "Buy credits"),
            small
                ? const Rect.fromLTRB(25, 495, 137.6, 543)
                : const Rect.fromLTRB(25, 737, 137.6, 785),
          ),
          if (!small) ...[
            (find.byType(ErrorCallout), const Rect.fromLTRB(16, 561, 374, 644)),
            (find.text(message), const Rect.fromLTRB(55, 574, 189.1, 631)),
            (
              find.widgetWithText(OutlinedButton, label),
              const Rect.fromLTRB(197.1, 582.5, 361, 622.5),
            ),
          ],
        ]);

        t.store.credits.value = spentComputer(rs.CreditsAction.seePlan);
        await tester.pumpAndSettle();
        expectPlaces(tester, [
          (
            find.textContaining("Your cloud computer is out"),
            small
                ? const Rect.fromLTRB(12, 312, 308, 348)
                : const Rect.fromLTRB(12, 554, 378, 590),
          ),
          (
            find.widgetWithText(CreditButton, "See plan"),
            small
                ? const Rect.fromLTRB(12, 356, 105.9, 404)
                : const Rect.fromLTRB(12, 598, 105.9, 646),
          ),
          (
            find.byType(BlockListView),
            small
                ? const Rect.fromLTRB(0, 76, 320, 304)
                : const Rect.fromLTRB(0, 103, 390, 546),
          ),
        ]);

        // A new chat, with no credit and then with an opening.
        final fresh = TestStore()..signIn();
        fresh.store.credits.value = out;
        await tester.pumpWidget(page(fresh));
        await tester.pumpAndSettle();
        expectPlaces(tester, [
          (
            find.byType(CreditLimit),
            small
                ? const Rect.fromLTRB(32, 257.1, 288, 379.1)
                : const Rect.fromLTRB(32, 412.4, 358, 534.4),
          ),
        ]);
        fresh.store.credits.value = creditsView(null, summary: creditSummary());
        fresh.apply(rs.HomesUpdate(homes: openingIn()));
        await tester.pumpAndSettle();
        expectPlaces(tester, [
          (
            find.text(opening.paragraphs.first),
            small
                ? const Rect.fromLTRB(32, 168, 238.9, 191)
                : const Rect.fromLTRB(32, 239.5, 238.9, 262.5),
          ),
          (
            find.text(opening.paragraphs.last),
            small
                ? const Rect.fromLTRB(32, 203, 288, 249)
                : const Rect.fromLTRB(32, 274.5, 307.5, 297.5),
          ),
          (
            find.byTooltip("Where new chats run"),
            small
                ? const Rect.fromLTRB(32, 469, 213.6, 513)
                : const Rect.fromLTRB(32, 517.5, 213.6, 561.5),
          ),
        ]);

        await openFiles(tester);
        final row = find.byKey(const ValueKey("archive.zip"));
        expectPlaces(tester, [
          if (!small) ...[
            (find.text("Files"), const Rect.fromLTRB(72, 63.5, 112.5, 86.5)),
            (find.byTooltip("Home"), const Rect.fromLTRB(124.5, 61, 204.9, 89)),
            (row, const Rect.fromLTRB(17, 264, 373, 320)),
          ],
          (
            find.byTooltip("New folder"),
            small
                ? const Rect.fromLTRB(176, 28, 216, 68)
                : const Rect.fromLTRB(246, 55, 286, 95),
          ),
          (
            find.byTooltip("More"),
            small
                ? const Rect.fromLTRB(272, 28, 312, 68)
                : const Rect.fromLTRB(342, 55, 382, 95),
          ),
        ]);
        final at = tester.getTopLeft(row).dy;
        for (final (part, rect) in [
          (
            find.text("archive.zip"),
            small
                ? const Rect.fromLTRB(73, 18.5, 184.5, 37.5)
                : const Rect.fromLTRB(73, 18.5, 254.5, 37.5),
          ),
          (
            find.text(formatBytes(5242880)),
            small
                ? const Rect.fromLTRB(200.5, 19, 251, 37)
                : const Rect.fromLTRB(270.5, 19, 321, 37),
          ),
          (
            find.text(longName),
            small
                ? const Rect.fromLTRB(73, 75.5, 187.8, 94.5)
                : const Rect.fromLTRB(73, 75.5, 257.8, 94.5),
          ),
        ]) {
          final found = tester.getRect(part).translate(0, -at);
          expect(found, rectMoreOrLessEquals(rect, epsilon: 0.1));
        }
        expect(tester.takeException(), isNull);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );
  }
}
