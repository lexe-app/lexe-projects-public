// The sync's state under the chats: a quiet word while it connects, and
// while it is offline, the web's words for that and why, on lines of their
// own. A chat that waits while the device can't sync says so in its header.

import 'dart:math' show max;
import 'dart:ui' show BoxHeightStyle;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        ChatUpdate,
        ChatView,
        ChatsUpdate,
        ConnectingSyncState,
        ErrorKind,
        ErrorView,
        LiveSyncState,
        OfflineSyncState,
        ReadySessionView,
        RefusedSyncState,
        RunView,
        SessionUpdate,
        SyncState;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatHeader, ChatPane;
import 'package:lexe_bot/style.dart' show LxTheme, Space;
import 'package:lexe_bot/widget/chats.dart' show ChatTile;
import 'package:lexe_bot/widget/components.dart' show Spinner;
import 'package:lexe_bot/widget/composer.dart' show Composer;
import 'package:lexe_bot/widget/credit_status.dart' show CreditStatus;
import 'package:lexe_bot/widget/sync.dart'
    show SyncOfflineLine, SyncRefusedBanner;

import 'fake.dart';
import 'fixtures.dart';
import 'phone_width_test.dart' show phone;

/// The core's words while lexe.bot can't be reached.
const String unreachable = "Can't reach lexe.bot. Trying again.";

/// The server's words for a socket it refused, longer than a line.
const String refused =
    "An account may have at most 32 sockets open at a time: close the app on "
    "another device, or wait for one of its sockets to close";

/// The app in a window of `size`, signed in, with the sync `state`.
Future<TestStore> pumpApp(
  WidgetTester tester,
  SyncState state, {
  Size size = const Size(1280, 800),
}) async {
  tester.view.physicalSize = size * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
  final t = TestStore()..signIn();
  t.apply(syncing(state));
  await tester.pumpWidget(LexeBotApp(store: t.store));
  await tester.pump();
  return t;
}

OfflineSyncState offline(String message) => OfflineSyncState(
  error: ErrorView(kind: ErrorKind.network, message: message),
);

const refusal = RefusedSyncState(
  error: ErrorView(kind: ErrorKind.other, message: refused),
);

/// The open chat's message waiting for its home.
ChatUpdate get waiting => ChatUpdate(
  chat: ChatView(
    id: "a",
    home: "cloud",
    title: "Look at my notes",
    run: RunView.queued,
    waitingSince: DateTime.now().millisecondsSinceEpoch,
    modelQuiet: false,
    pending: false,
    held: true,
    browser: false,
  ),
);

/// The offline line's words, as drawn.
RenderParagraph words(WidgetTester tester, String text) =>
    tester.renderObject<RenderParagraph>(
      find.descendant(
        of: find.byType(SyncOfflineLine),
        matching: find.text(text),
      ),
    );

void main() {
  for (final newChat in [false, true]) {
    for (final (size, scale) in [
      (const Size(390, 844), 1.0),
      (const Size(320, 568), 3.12),
      (const Size(390, 844), 3.12),
    ]) {
      final pane = newChat ? "new chat" : "open chat";
      testWidgets("refused sync leaves the composer usable in $pane at "
          "${size.width} x ${size.height}, text scale $scale", (tester) async {
        await phone(tester, size: size);
        tester.platformDispatcher.textScaleFactorTestValue = scale;
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        final t = TestStore()..signIn();
        const message = "Summarize my notes.";
        if (!newChat) t.openChat([userBlock("first", message)]);
        t.apply(syncing(refusal));
        await tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: Scaffold(body: ChatPane(store: t.store)),
          ),
        );

        final banner = find.byType(SyncRefusedBanner);
        final warning = find.text("This device stopped syncing");
        final signOut = find.widgetWithText(OutlinedButton, "Sign out");
        final input = find.byType(TextField);
        final send = find.byTooltip("Send");
        expect(warning.hitTestable(at: Alignment.topLeft), findsOne);
        expect(input.hitTestable(), findsOne);
        expect(send.hitTestable(), findsOne);
        expect(
          tester.getRect(input).top,
          greaterThan(tester.getRect(banner).bottom),
        );

        if (scale == 1) {
          final bottomPadding =
              tester.getRect(banner).bottom - tester.getRect(signOut).bottom;
          expect(bottomPadding, closeTo(Space.s300 + 1, 0.1));
          if (!newChat) {
            expect(find.text(message).hitTestable(), findsOne);
          }
        } else {
          await tester.ensureVisible(signOut);
          await tester.pump();
          expect(signOut.hitTestable(), findsOne);
          expect(input.hitTestable(), findsOne);
          expect(send.hitTestable(), findsOne);
        }
        expect(tester.takeException(), isNull);
      });
    }
  }

  for (final newChat in [false, true]) {
    for (final (size, safe, keyboard) in const [
      (Size(390, 844), FakeViewPadding(top: 47, bottom: 34), 0.0),
      (Size(320, 568), FakeViewPadding.zero, 0.0),
      (Size(320, 568), FakeViewPadding(top: 47, bottom: 34), 0.0),
      (Size(320, 568), FakeViewPadding.zero, 216.0),
    ]) {
      final pane = newChat ? "new chat" : "open chat";
      testWidgets(
        "refused sync cuts neither its heading nor the message box in $pane "
        "at ${size.width} x ${size.height}, safe area ${safe.top}, "
        "keyboard $keyboard",
        (tester) async {
          await phone(tester, size: size);
          tester.view.padding = safe;
          tester.view.viewPadding = safe;
          tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
          tester.platformDispatcher.textScaleFactorTestValue = 3.12;
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          final t = TestStore()..signIn();
          if (!newChat) t.openChat([userBlock("first", "Hello")]);
          t.apply(syncing(refusal));
          await tester.pumpWidget(
            MaterialApp(
              theme: LxTheme.light(),
              home: Scaffold(
                body: SafeArea(bottom: false, child: ChatPane(store: t.store)),
              ),
            ),
          );
          // With the keyboard up, only a line of the draft has room.
          if (keyboard == 0) {
            await tester.enterText(find.byType(TextField), "A fresh draft");
          }
          await tester.pumpAndSettle();

          final banner = tester.getRect(find.byType(SyncRefusedBanner));
          final controls = tester.getRect(find.byType(CreditStatus));
          final composer = tester.getRect(find.byType(Composer));
          final balance = find.textContaining(
            "credits left",
            findRichText: true,
          );
          debugPrint(
            "$pane ${size.width} safe ${safe.top} keyboard $keyboard: "
            "banner ${banner.height}, composer ${composer.height}, "
            "balance ${balance.hitTestable().evaluate().isNotEmpty}",
          );

          // The message box is whole.
          expect(composer.top, greaterThanOrEqualTo(controls.top - 0.1));
          expect(controls.top, greaterThanOrEqualTo(banner.bottom));
          expect(
            composer.bottom,
            lessThanOrEqualTo(size.height - max(safe.bottom, keyboard)),
          );

          // So is the first line of the warning's heading.
          final heading = tester.renderObject<RenderParagraph>(
            find.text("This device stopped syncing"),
          );
          final line = heading
              .getBoxesForSelection(
                const TextSelection(baseOffset: 0, extentOffset: 4),
                boxHeightStyle: BoxHeightStyle.max,
              )
              .single
              .toRect()
              .shift(heading.localToGlobal(Offset.zero));
          expect(line.top, greaterThanOrEqualTo(banner.top));
          expect(line.bottom, lessThanOrEqualTo(banner.bottom));

          // The balance shows whole above the box, or not at all.
          if (keyboard > 0) {
            expect(balance.hitTestable(), findsNothing);
            expect(find.bySemanticsLabel(RegExp("credits left")), findsNothing);
          } else {
            expect(balance.hitTestable(), findsOne);
            expect(
              tester.getRect(balance).bottom,
              lessThanOrEqualTo(composer.top),
            );
          }

          final signOut = find.widgetWithText(OutlinedButton, "Sign out");
          await tester.ensureVisible(signOut);
          await tester.pumpAndSettle();
          final button = tester.getRect(signOut);
          expect(button.top, greaterThanOrEqualTo(banner.top));
          expect(button.bottom, lessThanOrEqualTo(banner.bottom));
          expect(signOut.hitTestable(), findsOne);
          expect(tester.takeException(), isNull);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }
  }

  for (final scale in [1.0, 3.12]) {
    for (final (size, keyboard) in const [
      (Size(411, 914), 0.0),
      (Size(411, 914), 305.0),
      (Size(390, 844), 0.0),
      (Size(390, 844), 336.0),
      (Size(320, 568), 0.0),
      (Size(320, 568), 216.0),
    ]) {
      testWidgets(
        "refused sync never cuts through its button in a chat not sent at "
        "${size.width} x ${size.height}, keyboard $keyboard, text scale $scale",
        (tester) async {
          await phone(tester, size: size);
          const safe = FakeViewPadding(top: 24, bottom: 24);
          tester.view.padding = safe;
          tester.view.viewPadding = safe;
          tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          final t = TestStore()..signIn();
          t.openChat([userBlock("first", "Hello")]);
          t.apply(waiting);
          t.apply(syncing(refusal));
          await tester.pumpWidget(
            MaterialApp(
              theme: LxTheme.light(),
              home: Scaffold(
                body: SafeArea(bottom: false, child: ChatPane(store: t.store)),
              ),
            ),
          );
          await tester.pumpAndSettle();
          expect(find.text("Not sent"), findsWidgets);

          final banner = tester.getRect(find.byType(SyncRefusedBanner));
          final signOut = find.widgetWithText(OutlinedButton, "Sign out");
          bool whole(Rect button) =>
              button.top >= banner.top && button.bottom <= banner.bottom;

          // Before any scrolling the button is whole, or all out of sight.
          final button = tester.getRect(signOut);
          expect(
            whole(button) || button.top >= banner.bottom,
            isTrue,
            reason: "$button in $banner",
          );
          // At the usual text size it needs no scrolling, but for the smallest
          // phone with its keyboard up.
          if (scale == 1 && (size.width > 320 || keyboard == 0)) {
            expect(signOut.hitTestable(), findsOne);
            expect(whole(button), isTrue, reason: "$button in $banner");
          }

          // The last words can be read, and the button reached.
          final words = find.textContaining("is then lost.");
          await tester.ensureVisible(words);
          await tester.pumpAndSettle();
          expect(tester.getRect(words).top, lessThan(banner.bottom));
          await tester.ensureVisible(signOut);
          await tester.pumpAndSettle();
          expect(whole(tester.getRect(signOut)), isTrue);
          expect(signOut.hitTestable(), findsOne);
          expect(tester.takeException(), isNull);
        },
        variant: TargetPlatformVariant.only(TargetPlatform.android),
      );
    }
  }

  testWidgets(
    "refused sync shows its heading's first line over Chats with safe areas",
    (tester) async {
      await phone(tester, size: const Size(320, 568));
      const safe = FakeViewPadding(top: 47, bottom: 34);
      tester.view.padding = safe;
      tester.view.viewPadding = safe;
      tester.platformDispatcher.textScaleFactorTestValue = 3.12;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await pumpApp(tester, refusal, size: const Size(320, 568));
      final banner = tester.getRect(find.byType(SyncRefusedBanner));
      final heading = tester.renderObject<RenderParagraph>(
        find.text("This device stopped syncing"),
      );
      final line = heading.getBoxesForSelection(
        const TextSelection(baseOffset: 0, extentOffset: 4),
        boxHeightStyle: BoxHeightStyle.max,
      );
      expect(
        heading.localToGlobal(Offset(0, line.single.bottom)).dy,
        lessThanOrEqualTo(banner.bottom),
      );
      expect(tester.takeException(), isNull);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  testWidgets("refused sync leaves Chats usable at the largest text size", (
    tester,
  ) async {
    await phone(tester, size: const Size(320, 568));
    tester.platformDispatcher.textScaleFactorTestValue = 3.12;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await pumpApp(tester, refusal, size: const Size(320, 568));

    final warning = find.text("This device stopped syncing");
    final signOut = find.widgetWithText(OutlinedButton, "Sign out");
    final list = find.byType(CustomScrollView);
    final newChat = find.text("New chat");
    final scaffold = tester.widget<Scaffold>(find.byType(Scaffold));
    final bottomBar = find.byWidget(scaffold.bottomNavigationBar!);
    final bodyHeight =
        tester.getTopLeft(bottomBar).dy -
        tester.getBottomLeft(find.byType(AppBar)).dy;
    // The 312-point body leaves at least 156 points for chats.
    final minimumListHeight = bodyHeight / 2;
    final listHeight = tester.getSize(list).height;
    final bannerHeight = tester.getSize(find.byType(SyncRefusedBanner)).height;
    final bottomBarHeight = tester.getSize(bottomBar).height;
    debugPrint(
      "At 320 x 568, text scale 3.12: body $bodyHeight, banner $bannerHeight, "
      "list $listHeight (at least $minimumListHeight), bottom bar $bottomBarHeight",
    );

    expect(warning.hitTestable(at: Alignment.topLeft), findsOne);
    final chat = find.widgetWithText(ChatTile, "Look at my notes");
    final listScroll = find
        .descendant(of: list, matching: find.byType(Scrollable))
        .first;
    await tester.scrollUntilVisible(chat, 100, scrollable: listScroll);
    await tester.pump();
    expect(listHeight, greaterThanOrEqualTo(minimumListHeight - 0.1));
    expect(chat.hitTestable(), findsOne);
    expect(newChat.hitTestable(), findsOne);
    await tester.ensureVisible(signOut);
    await tester.pump();
    expect(signOut.hitTestable(), findsOne);
    expect(tester.takeException(), isNull);
  });

  for (final (window, size) in [
    ("wide", const Size(1280, 800)),
    ("phone", const Size(390, 844)),
  ]) {
    testWidgets("offline, the words show on a line, whole in the tooltip "
        "($window)", (tester) async {
      await pumpApp(tester, offline(unreachable), size: size);
      expect(words(tester, "Offline, retrying").maxLines, isNull);
      expect(words(tester, unreachable).maxLines, 1);
      expect(find.byTooltip(unreachable), findsOne);
    });

    testWidgets("a chat that waits says it is offline, or not sent, in its "
        "header ($window)", (tester) async {
      final t = await pumpApp(tester, offline(unreachable), size: size);
      // A phone pushes the chat's page. The header's spinner never
      // settles, so the push is pumped for its length.
      await tester.tap(find.widgetWithText(ChatTile, "Look at my notes"));
      t.openChat([]);
      t.apply(waiting);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      Finder header(Finder finder) =>
          find.descendant(of: find.byType(ChatHeader), matching: finder);
      expect(header(find.text("Offline, retrying")), findsOne);
      expect(header(find.byType(Spinner)), findsOne);

      const error = ErrorView(kind: ErrorKind.other, message: "Out of step");
      t.apply(syncing(const RefusedSyncState(error: error)));
      await tester.pump();
      expect(header(find.text("Not sent")), findsOne);
      expect(header(find.byType(Spinner)), findsNothing);

      t.apply(
        const SessionUpdate(session: ReadySessionView(account: readyAccount)),
      );
      await tester.pump();
      expect(header(find.textContaining("Waiting for ")), findsOne);
    });

    testWidgets("words longer than the line are cut, and whole once tapped "
        "($window)", (tester) async {
      await pumpApp(tester, offline(refused), size: size);
      final cut = words(tester, refused);
      expect(cut.didExceedMaxLines, isTrue);
      final line = cut.size.height;
      expect(find.byTooltip(refused), findsOne);

      await tester.tap(find.byType(SyncOfflineLine));
      await tester.pump();
      final whole = words(tester, refused);
      expect(whole.didExceedMaxLines, isFalse);
      expect(whole.size.height, greaterThan(line));

      await tester.tap(find.byType(SyncOfflineLine));
      await tester.pump();
      expect(words(tester, refused).didExceedMaxLines, isTrue);
    });
  }

  testWidgets("connecting, a quiet word; live, nothing", (tester) async {
    final t = await pumpApp(tester, const ConnectingSyncState());
    expect(find.text("Connecting"), findsOne);
    expect(find.byType(SyncOfflineLine), findsOne);
    expect(
      find.descendant(
        of: find.byType(SyncOfflineLine),
        matching: find.byType(Text),
      ),
      findsNothing,
    );

    t.apply(syncing(offline(unreachable)));
    await tester.pump();
    expect(find.text("Connecting"), findsNothing);
    expect(find.text("Offline, retrying"), findsOne);
    expect(find.text(unreachable), findsOne);

    t.apply(
      const SessionUpdate(session: ReadySessionView(account: readyAccount)),
    );
    await tester.pump();
    expect(find.text(unreachable), findsNothing);
  });

  testWidgets("a first sync lists the chats made here, and says the rest "
      "are loading", (tester) async {
    final t = await pumpApp(tester, const ConnectingSyncState());
    t.apply(syncing(const ConnectingSyncState(), firstSync: true));
    await tester.pump();
    expect(find.text("Loading chats…"), findsOne);
    expect(find.text("Your chats will show here."), findsNothing);

    t.apply(ChatsUpdate(chats: [chatSummary("a", "Plan a trip")]));
    await tester.pump();
    expect(find.text("Plan a trip"), findsOne);
    expect(find.text("Loading chats…"), findsOne);

    t.apply(syncing(const LiveSyncState()));
    await tester.pump();
    expect(find.text("Plan a trip"), findsOne);
    expect(find.text("Loading chats…"), findsNothing);

    t.apply(const ChatsUpdate(chats: []));
    await tester.pump();
    expect(find.text("Your chats will show here."), findsOne);
  });

  testWidgets("on the fake, lexe.bot out of reach says so", (tester) async {
    final store = startFake("sync_offline");
    tester.view.physicalSize =
        const Size(1280, 800) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpWidget(LexeBotApp(store: store));
    await untilShown(
      tester,
      find.descendant(
        of: find.byType(SyncOfflineLine),
        matching: find.text(unreachable),
      ),
    );
  });
}
