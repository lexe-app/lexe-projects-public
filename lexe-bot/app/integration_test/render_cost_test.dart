// Measures what drawing the fake's render-cost texts costs
// (`render-cost:<name>` in lexe_bot_client::fake), in a profile build on
// macOS. Run by hand:
//
//   flutter drive --profile -d macos --flavor design \
//     --driver=test_driver/perf_driver.dart \
//     --target=integration_test/render_cost_test.dart \
//     [--dart-define=RENDER_COST_MODE=streamed] \
//     [--dart-define=RENDER_COST_TEXTS=prose,list] \
//     [--dart-define=RENDER_COST_SEMANTICS=true] \
//     [--dart-define=LEXE_BOT_WINDOW=390x844]
//
// `whole` (the default mode) has each reply written whole, then opens its
// chat again; `streamed` has it stream in 200 pieces. Each measurement is
// printed and appended to `render-cost.jsonl` in the app's temporary
// directory as it ends. The semantics tree, which a screen reader reads, is
// off unless RENDER_COST_SEMANTICS turns it on.
//
// The probe and the measurement are `frame_probe.dart`'s.

import 'dart:convert' show jsonEncode;
import 'dart:io' show Directory, File, FileMode;

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart' show MediaQuery;
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxBreakpoints;

import 'frame_probe.dart';
import 'harness.dart' show sizeWindow;

const String mode = String.fromEnvironment(
  "RENDER_COST_MODE",
  defaultValue: "whole",
);

const bool semantics = bool.fromEnvironment("RENDER_COST_SEMANTICS");

const List<String> allTexts = [
  "control",
  "prose",
  "math-same",
  "math-inline",
  "math-display",
  "table-tall",
  "table-wide",
  "list",
  "paragraphs",
  "links",
  "bare-urls",
  "footnotes",
  "code-big",
  "code-coloured",
  "code-blocks",
  "code-spans",
  "long-word",
  "long-code",
  "emphasis",
  "headings",
  "math-500",
  "list-999",
  "table-2000",
  "tables-tall",
  "tables-wide",
];

final File results = File("${Directory.systemTemp.path}/render-cost.jsonl");

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  logger.init();

  testWidgets(
    "render cost",
    (tester) async {
      sizeWindow(tester);
      const named = String.fromEnvironment("RENDER_COST_TEXTS");
      final texts = named.isEmpty ? allTexts : named.split(",");

      final store = ClientStore.client(
        AppClient.fake(scenario: "signed_in", takesPayment: true),
      );
      addTearDown(store.close);
      await tester.pumpWidget(LexeBotApp(store: store));
      // Frames as the app asks for them, as outside a test.
      binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
      final probe = Probe();
      addTearDown(probe.close);

      Future<void> until(bool Function() done) async {
        final end = DateTime.now().add(deadline);
        while (!done()) {
          if (DateTime.now().isAfter(end)) fail("Timed out");
          await Future<void>.delayed(const Duration(milliseconds: 20));
        }
      }

      await until(() => store.session.value is rs.ReadySessionView);
      await probe.idle();
      // A phone opens on its chats: its open chat is a page pushed over them.
      final home = tester.element(find.byType(LexeBotApp));
      if (MediaQuery.sizeOf(home).width < LxBreakpoints.wide) {
        await tester.tap(find.text("New chat").first);
        await probe.idle();
      }

      // The highlighter's grammars and the math's fonts.
      store
        ..dispatch(const rs.OpenChatIntent())
        ..dispatch(const rs.SendIntent(text: "render-cost:warm"));
      await until(() => sentinelIn(store, "End of warm:") != null);
      await probe.idle();

      final rows = <Map<String, Object?>>[];
      Future<void> row(
        String text,
        String phase,
        Map<String, Object?> m,
      ) async {
        final row = {"text": text, "phase": phase, ...m};
        rows.add(row);
        final line = jsonEncode(row);
        await results.writeAsString("$line\n", mode: FileMode.append);
        // ignore: avoid_print
        print("render-cost: $line");
      }

      for (final text in texts) {
        final sentinel = "End of $text:";
        final keyword = mode == "streamed"
            ? "render-cost:$text:streamed"
            : "render-cost:$text";
        store.dispatch(const rs.OpenChatIntent());
        await probe.idle();
        final arrived = await probe.measure(
          () => sentinelIn(store, sentinel) != null,
          () => store.dispatch(rs.SendIntent(text: keyword)),
        );
        arrived["sentinel"] = sentinelIn(store, sentinel);
        await row(text, mode, arrived);
        if (mode != "whole" || arrived["timedOut"] == true) continue;

        final chat = store.chat.value?.id;
        store.dispatch(const rs.OpenChatIntent());
        await until(() => sentinelIn(store, sentinel) == null);
        await probe.idle();
        final opened = await probe.measure(
          () => sentinelIn(store, sentinel) != null,
          () => store.dispatch(rs.OpenChatIntent(chat: chat)),
        );
        await row(text, "reopened", opened);
      }
      binding.reportData = {"rows": rows};
    },
    semanticsEnabled: semantics,
    timeout: const Timeout(Duration(minutes: 90)),
  );
}
