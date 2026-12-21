// Measures what the rest of a chat costs to draw, beyond a reply's text: a
// command's output as it streams, a long result in one line, a long chat, a
// person's long message, a large folder. Each scene plays a `render-cost:`
// scene of lexe_bot_client::fake, in a profile build on macOS, at a
// desktop's size. Run by hand:
//
//   flutter drive --profile -d macos --flavor design \
//     --driver=test_driver/perf_driver.dart \
//     --target=integration_test/draw_cost_test.dart \
//     [--dart-define=DRAW_COST_SCENES=output-1m,chat-1000] \
//     [--dart-define=RENDER_COST_SEMANTICS=true]
//
// Each measurement is printed and appended to `draw-cost.jsonl` in the app's
// temporary directory as it ends. The semantics tree is off unless
// RENDER_COST_SEMANTICS turns it on. The probe and the measurement are
// `frame_probe.dart`'s.

import 'dart:async' show FutureOr;
import 'dart:convert' show jsonEncode;
import 'dart:io' show Directory, File, FileMode;

import 'package:app_rs_dart/ffi/app_rs.dart' show AppClient;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/logger.dart' as logger;
import 'package:lexe_bot/route/files.dart' show FilesPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/widget/composer.dart' show Composer;

import 'frame_probe.dart';
import 'harness.dart' show sizeWindow;

const bool semantics = bool.fromEnvironment("RENDER_COST_SEMANTICS");

/// How long a scene's step may take.
const Duration long = Duration(minutes: 15);

/// What a scene is given: the tester, the store, a step that measures, and
/// one that opens the chat again first.
typedef Scene =
    Future<void> Function(
      WidgetTester tester,
      ClientStore store,
      Step step,
      Reopen reopen,
    );

/// Opens the chat again and measures, as `phase`, until `shows`.
typedef Reopen =
    Future<void> Function(
      String phase,
      bool Function() shows, {
      Map<String, bool Function()> marks,
    });

/// Measures `act` until `shows` holds, as `phase`.
typedef Step =
    Future<void> Function(
      String phase,
      bool Function() shows,
      FutureOr<void> Function() act, {
      Map<String, bool Function()> marks,
      Duration deadline,
    });

final File results = File("${Directory.systemTemp.path}/draw-cost.jsonl");

void send(ClientStore store, String text) =>
    store.dispatch(rs.SendIntent(chat: store.chat.value?.id, text: text));

bool Function() ended(ClientStore store, String name) =>
    () => sentinelIn(store, "End of $name:") != null;

/// The open chat's call, if it has one.
rs.ToolCallBlockContent? call(ClientStore store) {
  for (final key in store.blocks.keys) {
    if (store.blocks[key].value.content case final rs.ToolCallBlockContent c) {
      return c;
    }
  }
  return null;
}

/// The chat's list of blocks, which scrolls.
ScrollableState blockList(WidgetTester tester) => tester.state(
  find
      .descendant(
        of: find.byWidgetPredicate((w) => w is ListView && w.reverse),
        matching: find.byType(Scrollable),
      )
      .first,
);

/// Whether a call's card is open: it shows its output.
bool opened() => find.text("Output").evaluate().isNotEmpty;

/// The output scenes' command's card, by its title.
final Finder commandCard = find.textContaining("find / -name");

/// The result scenes' search's card, by its title.
final Finder searchCard = find.textContaining("Searched your mail");

/// The line that the result scenes' finished turn folds its steps under,
/// the search among them.
final Finder searchSteps = find.text("1 step");

/// Scrolls the chat to its top, until `there`: a lazy list learns how long
/// it is as it goes.
Future<void> toTop(WidgetTester tester, bool Function() there) async {
  for (var i = 0; i < 20 && !there(); i++) {
    final list = blockList(tester);
    list.position.jumpTo(list.position.maxScrollExtent);
    await Future<void>.delayed(const Duration(milliseconds: 50));
  }
}

/// The composer's text field.
final Finder composerField = find.descendant(
  of: find.byType(Composer),
  matching: find.byType(TextField),
);

Finder inFiles(Finder finder) =>
    find.descendant(of: find.byType(FilesPage), matching: finder);

/// A person's message of `size` bytes: prose, or one unbroken line.
String message(int size, {required bool prose}) {
  if (!prose) return "a" * size;
  const sentence = "The notes say what changed this week and what to do next. ";
  final paragraph = "${(sentence * 6).trim()}\n\n";
  return (paragraph * (size ~/ paragraph.length + 1)).substring(0, size);
}

final Map<String, Scene> scenes = {
  // A command that prints much: while it runs, and once it is done.
  for (final size in ["100k", "1m", "5m"])
    "output-$size": (tester, store, step, reopen) async {
      final name = "output-$size";
      await step(
        "streamed",
        ended(store, name),
        () => send(store, "render-cost:$name"),
        marks: {"done": () => call(store)?.status == rs.ToolStatus.done},
        deadline: long,
      );
    },
  // The same, opened by a person as soon as it runs.
  for (final size in ["1m", "5m"])
    "output-$size-open": (tester, store, step, reopen) async {
      final name = "output-$size";
      await step(
        "streamed",
        ended(store, name),
        () async {
          send(store, "render-cost:$name");
          await until(
            () =>
                call(store)?.status == rs.ToolStatus.running &&
                commandCard.evaluate().isNotEmpty,
          );
          await tester.tap(commandCard);
        },
        marks: {
          "open": opened,
          "done": () => call(store)?.status == rs.ToolStatus.done,
        },
        deadline: long,
      );
    },
  // A result in one line: drawn as it comes, closed; as the chat opens
  // again, in its turn's folded steps; those opened; and it opened.
  for (final size in ["50k", "150k", "400k"])
    "result-$size": (tester, store, step, reopen) async {
      final name = "result-$size";
      bool card() => searchCard.evaluate().isNotEmpty;
      await step(
        "arrived",
        ended(store, name),
        () => send(store, "render-cost:$name"),
      );
      await reopen("reopened closed", ended(store, name));
      await step("steps opened", card, () => tester.tap(searchSteps));
      await step("opened", opened, () => tester.tap(searchCard));
      await reopen(
        "reopened open",
        ended(store, name),
        marks: {"open": opened},
      );
    },
  // The same, out of view above a reply: its steps scrolled to, folded;
  // those opened; it opened; and scrolled away and back to, open.
  for (final size in ["50k", "150k", "400k"])
    "result-$size-above": (tester, store, step, reopen) async {
      final name = "result-$size-above";
      bool card() => searchCard.evaluate().isNotEmpty;
      bool steps() => searchSteps.evaluate().isNotEmpty;
      await step(
        "arrived",
        ended(store, name),
        () => send(store, "render-cost:$name"),
      );
      await reopen("reopened", ended(store, name), marks: {"steps": steps});
      await step("scrolled closed", steps, () => toTop(tester, steps));
      await step("steps opened", card, () => tester.tap(searchSteps));
      await step("opened", opened, () => tester.tap(searchCard));
      blockList(tester).position.jumpTo(0);
      await until(() => !card());
      await Future<void>.delayed(const Duration(milliseconds: 1500));
      await step(
        "scrolled open",
        opened,
        () => toTop(tester, card),
        deadline: const Duration(seconds: 60),
      );
    },
  // A chat of `n` messages: read, opened again, then an answer streamed in
  // 200 pieces; with a file of 2 MiB open on its home, if `-file`.
  for (final n in [0, 200, 1000, 5000])
    for (final file in [false, true])
      "chat-$n${file ? "-file" : ""}": (tester, store, step, reopen) async {
        if (file) {
          await step(
            "files",
            ended(store, "files"),
            () => send(store, "render-cost:files"),
          );
          final home = store.chat.value!.home;
          await step(
            "file read",
            () => store.homes.value.any(
              (h) => h.files.file?.state is rs.TextFileState,
            ),
            () => store.dispatch(
              rs.ReadFileIntent(home: home, path: "render-cost/lines.txt"),
            ),
          );
        }
        final name = "chat-$n";
        await step(
          "read",
          ended(store, name),
          () => send(store, "render-cost:$name"),
          deadline: long,
        );
        await reopen("reopened", ended(store, name));
        await step(
          "streamed",
          ended(store, "answer-1k"),
          () => send(store, "render-cost:answer-1k:streamed"),
        );
      },
  // Another device's message: drawn as it comes, as the chat opens again,
  // and all of it, if it shows cut.
  for (final size in ["100k", "1m"])
    for (final kind in ["prose", "line"])
      "user-$size-$kind": (tester, store, step, reopen) async {
        final name = "user-$size-$kind";
        await step(
          "drawn",
          ended(store, name),
          () => send(store, "render-cost:$name"),
          deadline: long,
        );
        await reopen("reopened", ended(store, name));
        final more = find.textContaining("Show all");
        if (more.evaluate().isEmpty) return;
        await step(
          "opened",
          () => find.text("Show less").evaluate().isNotEmpty,
          () => tester.tap(more.first),
          deadline: long,
        );
      },
  // A person's message of 99,000 characters: written (as if pasted), then
  // sent.
  for (final prose in [true, false])
    "composer-99k-${prose ? "prose" : "line"}":
        (tester, store, step, reopen) async {
          final text = "render-cost:user ${message(99000, prose: prose)}";
          await step(
            "written",
            () => true,
            () =>
                tester.widget<TextField>(composerField).controller!.text = text,
          );
          final sendButton = find.byWidgetPredicate(
            (w) => w is IconButton && (w.tooltip?.startsWith("Send") ?? false),
          );
          if (tester.widget<IconButton>(sendButton).onPressed == null) {
            fail("Send is disabled");
          }
          await step(
            "sent",
            ended(store, "user"),
            () => tester.tap(sendButton),
          );
        },
  // A paste that would take the composer's text past the cap, as a
  // keyboard's edit.
  "paste-over-cap": (tester, store, step, reopen) async {
    final text = message(101000, prose: true);
    await step(
      "pasted",
      () =>
          find.text("Pasted text.txt").evaluate().isNotEmpty ||
          tester.widget<TextField>(composerField).controller!.text == text,
      // An integration test's `enterText` reaches no field, so the edit
      // goes to the field as the platform's text input gives it.
      () => tester
          .state<EditableTextState>(
            find.descendant(
              of: composerField,
              matching: find.byType(EditableText),
            ),
          )
          .updateEditingValue(
            TextEditingValue(
              text: text,
              selection: TextSelection.collapsed(offset: text.length),
            ),
          ),
    );
  },
  // A folder of 1,000 files, opened.
  "dir-1000": (tester, store, step, reopen) async {
    await step(
      "files",
      ended(store, "files"),
      () => send(store, "render-cost:files"),
    );
    await tester.tap(find.byTooltip("Files"));
    await until(() => inFiles(find.text("render-cost")).evaluate().isNotEmpty);
    await tester.tap(inFiles(find.text("render-cost")));
    await until(() => inFiles(find.text("many")).evaluate().isNotEmpty);
    await Future<void>.delayed(const Duration(milliseconds: 1500));
    await step(
      "listed",
      () => inFiles(find.text("file-0001.txt")).evaluate().isNotEmpty,
      () => tester.tap(inFiles(find.text("many"))),
    );
  },
};

Future<void> until(bool Function() done) async {
  final end = DateTime.now().add(deadline);
  while (!done()) {
    if (DateTime.now().isAfter(end)) fail("Timed out");
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
}

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  logger.init();

  const named = String.fromEnvironment("DRAW_COST_SCENES");
  final names = named.isEmpty ? scenes.keys.toList() : named.split(",");

  for (final name in names) {
    testWidgets(
      "draw cost: $name",
      (tester) async {
        final scene = scenes[name];
        if (scene == null) fail("No scene $name");
        sizeWindow(tester);
        final store = ClientStore.client(
          AppClient.fake(scenario: "connections_none", pays: rs.Pays.here),
        );
        addTearDown(store.close);
        await tester.pumpWidget(LexeBotApp(store: store));
        // Frames as the app asks for them, as outside a test.
        binding.framePolicy =
            LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
        final probe = Probe();
        addTearDown(probe.close);

        await until(() => store.session.value is rs.ReadySessionView);
        await probe.idle();
        // The highlighter's grammars and the math's fonts.
        store
          ..dispatch(const rs.OpenChatIntent())
          ..dispatch(const rs.SendIntent(text: "render-cost:warm"));
        await until(() => sentinelIn(store, "End of warm:") != null);
        await probe.idle();

        Future<void> step(
          String phase,
          bool Function() shows,
          FutureOr<void> Function() act, {
          Map<String, bool Function()> marks = const {},
          Duration deadline = deadline,
        }) async {
          final m = await probe.measure(
            shows,
            act,
            marks: marks,
            deadline: deadline,
          );
          final row = {"scene": name, "phase": phase, ...m};
          final line = jsonEncode(row);
          await results.writeAsString("$line\n", mode: FileMode.append);
          // ignore: avoid_print
          print("draw-cost: $line");
          if (m["timedOut"] == true) fail("$name: $phase timed out");
        }

        Future<void> reopen(
          String phase,
          bool Function() shows, {
          Map<String, bool Function()> marks = const {},
        }) async {
          final chat = store.chat.value?.id;
          store.dispatch(const rs.OpenChatIntent());
          await until(() => !shows());
          await probe.idle();
          await step(
            phase,
            shows,
            () => store.dispatch(rs.OpenChatIntent(chat: chat)),
            marks: marks,
          );
        }

        await scene(tester, store, step, reopen);
      },
      semanticsEnabled: semantics,
      timeout: const Timeout(Duration(minutes: 60)),
    );
  }
}
