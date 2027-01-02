// The live view of an incognito chat's private browser: what offers it, what
// it shows while the run goes, and that nothing of the page stays after.

import 'dart:ui' as ui;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        EndIncognitoIntent,
        FrameLiveViewEvent,
        Intent,
        LiveControl,
        LiveInput,
        LockIntent,
        SignOutIntent,
        StateLiveViewEvent,
        StopIntent,
        TextLiveInput;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter/services.dart' show UndoDirection, UndoManager;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/live_view.dart' show keysSentinel;
import 'package:lexe_bot/route/chat.dart' show ChatHeader;
import 'package:lexe_bot/route/live_view.dart' show LiveViewPage;
import 'package:lexe_bot/widget/live_stage.dart' show LiveStage;

import 'composer_test.dart' show png;
import 'incognito_client.dart';
import 'incognito_test.dart'
    show desktop, largePhone, pumpApp, send, start, type;
import 'live_view_test.dart' show doing, page, tabState;

const everywhere = TargetPlatformVariant({
  TargetPlatform.macOS,
  TargetPlatform.android,
  TargetPlatform.iOS,
});

Finder inHeader(Finder finder) =>
    find.descendant(of: find.byType(ChatHeader), matching: finder);

/// The header's "Browser".
Finder get browserButton => find.bySemanticsLabel("See the agent's browser");
final watch = find.text("Watch");
final shownPage = find.descendant(
  of: find.byType(LiveStage),
  matching: find.byType(RawImage),
);

/// Draws past a page's transition. A turn's spinner never settles.
Future<void> turnPage(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(seconds: 1));
  await tester.pump();
}

/// The app, with an incognito chat whose turn browses the shop.
Future<IncognitoClient> browsing(WidgetTester tester, {Size? size}) async {
  final phone =
      defaultTargetPlatform == TargetPlatform.android ||
      defaultTargetPlatform == TargetPlatform.iOS;
  final client = await pumpApp(
    tester,
    size: size ?? (phone ? largePhone : desktop),
  );
  await start(tester);
  await type(tester, "private mugs");
  await send(tester);
  expect(browserButton, findsNothing);
  client.browse();
  await turnPage(tester);
  return client;
}

/// Opens the live view from `offer` and shows the shop's page in it. Gives
/// the picture drawn.
Future<ui.Image> open(
  WidgetTester tester,
  IncognitoClient client, {
  Finder? offer,
}) async {
  await tester.tap(offer ?? browserButton);
  await turnPage(tester);
  expect(find.byType(LiveViewPage), findsOne);
  client.view!.tell(
    FrameLiveViewEvent(
      data: png,
      width: page.width.toInt(),
      height: page.height.toInt(),
      view: tabState(),
    ),
  );
  final deadline = DateTime.now().add(const Duration(seconds: 30));
  while (shownPage.evaluate().isEmpty) {
    if (DateTime.now().isAfter(deadline)) fail("No frame was drawn");
    // The picture is decoded outside the test's clock.
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 5)),
    );
    await tester.pump();
  }
  expect(find.text("Sign in · Shop"), findsOne);
  expect(find.text("shop.example"), findsOne);
  return tester.widget<RawImage>(shownPage).image!;
}

/// Nothing of the page is drawn or held, `drawn` its last picture.
void expectForgotten(ui.Image drawn) {
  expect(
    find.textContaining(RegExp("shop", caseSensitive: false)),
    findsNothing,
  );
  expect(shownPage, findsNothing);
  expect(drawn.debugGetOpenHandleStackTraces(), isEmpty);
  final cache = PaintingBinding.instance.imageCache;
  expect((cache.currentSize, cache.liveImageCount), (0, 0));
}

void main() {
  group("an incognito chat's browser", () {
    for (final from in ["header", "call"]) {
      testWidgets("opens from the $from, and says it closed once the run is "
          "done", (tester) async {
        final client = await browsing(tester);
        final drawn = await open(
          tester,
          client,
          offer: from == "call" ? watch : null,
        );
        expect(doing(tester), "Watching");

        client.reply("The shop sells mugs.");
        await turnPage(tester);
        expect(find.text(browserClosed), findsOne);
        expect(doing(tester), "Closed");
        expectForgotten(drawn);

        await tester.tap(find.byTooltip("Close"));
        await tester.pumpAndSettle();
        expect(find.byType(LiveViewPage), findsNothing);
        expect(browserButton, findsNothing);
        expect(watch, findsNothing);
      }, variant: everywhere);
    }

    testWidgets("closes under the person in control as the run stops", (
      tester,
    ) async {
      final client = await browsing(tester);
      final drawn = await open(tester, client);
      await tester.tap(find.text("Take control"));
      client.view!.tell(
        StateLiveViewEvent(view: tabState(control: LiveControl.mine)),
      );
      await turnPage(tester);
      expect(doing(tester), "You have control");

      client.t.store.dispatch(StopIntent(chat: client.chat.id));
      await turnPage(tester);
      expect(find.text(browserClosed), findsOne);
      expect(doing(tester), "Closed");
      expectForgotten(drawn);
      for (final gone in ["Keyboard", "Give back control"]) {
        expect(find.text(gone), findsNothing);
      }
      expect(find.textContaining("What you type"), findsNothing);
      final take = find.widgetWithText(FilledButton, "Take control");
      expect(tester.widget<FilledButton>(take).enabled, isFalse);
    }, variant: everywhere);

    for (final (how, intent) in <(String, Intent Function(String))>[
      ("End", (chat) => EndIncognitoIntent(chat: chat)),
      ("a lock", (_) => const LockIntent()),
      ("a sign-out", (_) => const SignOutIntent()),
    ]) {
      testWidgets("is gone after $how", (tester) async {
        final client = await browsing(tester);
        final drawn = await open(tester, client);
        client.t.store.dispatch(intent(client.chat.id));
        // Not one frame more shows the page or the chat.
        await tester.pump();
        await tester.pump();
        expect(shownPage, findsNothing);
        await tester.pumpAndSettle();
        expect(find.byType(LiveViewPage), findsNothing);
        expectForgotten(drawn);
        expect(
          find.textContaining(RegExp("mugs|private browser")),
          findsNothing,
        );
        expect(client.view!.calls.last, "close");
        expect(tester.takeException(), isNull);
      }, variant: everywhere);
    }

    testWidgets("is offered by no earlier run's calls", (tester) async {
      final client = await browsing(tester);
      expect(browserButton, findsOne);
      expect(watch, findsOne);
      client.t.store.dispatch(StopIntent(chat: client.chat.id));
      await tester.pumpAndSettle();
      expect(browserButton, findsNothing);
      expect(watch, findsNothing);

      await type(tester, "and now?");
      await send(tester);
      client.reply("Let me", streaming: true);
      await turnPage(tester);
      expect(browserButton, findsNothing);
      expect(watch, findsNothing);
    }, variant: everywhere);

    testWidgets("takes control, and keeps nothing typed", (tester) async {
      final client = await browsing(tester);
      await open(tester, client);
      await tester.tap(find.text("Take control"));
      await tester.pump();
      final view = client.view!;
      expect(view.calls, contains("take"));
      view.tell(StateLiveViewEvent(view: tabState(control: LiveControl.mine)));
      await turnPage(tester);

      if (find.text("Keyboard").evaluate().isNotEmpty) {
        await tester.tap(find.text("Keyboard"));
        await tester.pump();
      }
      List<LiveInput> sent() => view.sent.expand((events) => events).toList();
      final keys = find.descendant(
        of: find.byType(LiveStage),
        matching: find.byType(TextField),
      );

      // As a keyboard that composes each word sends it.
      const word = "${keysSentinel}hunter2";
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: word,
          selection: TextSelection.collapsed(offset: word.length),
          composing: TextRange(start: keysSentinel.length, end: word.length),
        ),
      );
      await tester.pump(const Duration(seconds: 1));
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: word,
          selection: TextSelection.collapsed(offset: word.length),
        ),
      );
      await tester.pump(const Duration(seconds: 1));
      expect(sent(), [const TextLiveInput(text: "hunter2")]);

      final field = tester.widget<TextField>(keys);
      expect(field.controller!.text, keysSentinel);
      expect(field.enableIMEPersonalizedLearning, isFalse);
      expect(field.autofillHints, isNull);
      // An undo brings back none of it, which would type it once more.
      // Android asks for none.
      if (defaultTargetPlatform != TargetPlatform.android) {
        UndoManager.client!.handlePlatformUndo(UndoDirection.undo);
      }
      await tester.pump(const Duration(seconds: 1));
      expect(sent(), [const TextLiveInput(text: "hunter2")]);
      final store = client.t.store;
      expect(store.drafts, isEmpty);
      expect("${client.t.dispatched}", isNot(contains("hunter2")));
    }, variant: everywhere);
  });
}
