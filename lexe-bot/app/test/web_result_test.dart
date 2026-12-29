// What a finished web call found, as its card shows it once opened: the
// calls of `../fixtures/web-results.json`, which the web's tests read too.

import 'dart:convert' show jsonDecode, jsonEncode;
import 'dart:io' show File;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show RunView, TextOutputPart, ToolCallBlockContent, ToolStatus, ToolTitle;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/tool_calls.dart' show unmarked;
import 'package:lexe_bot/widget/blocks.dart' show BlockActions, ToolCallCard;
import 'package:lexe_bot/widget/markdown.dart' show pageLink;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fixtures.dart';

/// The fixture's calls by name: each one's arguments and output.
final Map<String, dynamic> calls =
    jsonDecode(File("../fixtures/web-results.json").readAsStringSync())
        as Map<String, dynamic>;

/// The fixture's call `call` to tool `name`, ended in `status`, opened.
Future<void> show(
  WidgetTester tester,
  String name,
  String call, {
  ToolStatus status = ToolStatus.done,
}) async {
  final {"input": input, "output": output} = calls[call] as Map;
  final t = TestStore()..signIn();
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: SingleChildScrollView(
          child: SizedBox(
            width: 480,
            // A card of its own per call, so it opens closed.
            child: ToolCallCard(
              key: ValueKey(call),
              call: ToolCallBlockContent(
                node: "n-call",
                name: name,
                title: ToolTitle(action: name),
                input: jsonEncode(input),
                status: status,
                output: [
                  TextOutputPart(
                    text: output is String ? output : jsonEncode(output),
                  ),
                ],
                effects: [],
                watch: false,
              ),
              actions: BlockActions(
                dispatch: t.store.dispatch,
                send: (_) {},
                goOn: () {},
                picture: t.store.picture,
                attached: t.store.attached,
                report: t.store.reportReply,
                blocks: t.store.blocks,
                models: t.store.models,
                homes: t.store.homes,
                settings: t.store.settings,
                modelName: t.store.modelName,
                chat: "a",
                run: RunView.idle,
                onEdit: (_) {},
                onCredits: () {},
                onMemory: () {},
                onAbout: () {},
                onFile: (_, {folder = false}) {},
                onBrowser: ({required control}) {},
              ),
            ),
          ),
        ),
      ),
    ),
  );
  // The header, which opens the card.
  await tester.tap(find.byType(InkWell).first);
  await tester.pumpAndSettle();
}

void main() {
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  testWidgets("a search shows each page's title, site and text", (
    tester,
  ) async {
    await show(tester, "web_search", "search");
    for (final title in [
      "Result 1 for quokka diet",
      "Result 2 for quokka diet",
      "Result 4 for quokka diet",
    ]) {
      expect(find.text(title), findsOne);
    }
    expect(find.text("example.com"), findsExactly(2));
    expect(find.text("b.example"), findsOne);
    expect(find.text("javascript:alert(1)"), findsOne);
    // A cut text ends in "…".
    expect(find.textContaining(RegExp(r"^Page 1 on .*quokka …$")), findsOne);
    expect(find.text("What page 2 says of quokka diet."), findsOne);
    expect(find.textContaining("untrusted"), findsNothing);
  });

  testWidgets(
    "a search that says which of its request's it is shows its pages",
    (tester) async {
      await show(tester, "web_search", "counted");
      expect(find.text("Result 1 for quokka diet"), findsOne);
      expect(find.text("Result 2 for quokka diet"), findsOne);
      final counted = jsonEncode((calls["counted"] as Map)["output"]);
      expect(find.text(counted), findsNothing);
    },
  );

  testWidgets("outside markdown's marks drop, HTML is text, only pages link", (
    tester,
  ) async {
    final copied = copies(tester);
    await show(tester, "web_search", "search");
    const title = "Quokkas <b>eat</b> leaves";
    const text = "<img src=x onerror=alert(1)> Leaves, mostly.";
    expect(find.text(title), findsOne);
    expect(find.text(text), findsOne);

    // The output's copy, under the input's, as it shows.
    await tester.tap(find.byTooltip("Copy").last);
    await tester.pump();
    expect(copied.single, contains("$title\nhttps://a@b.example/\n$text"));

    // `https://a@b.example/` opens b.example, and `javascript:` runs, so
    // neither opens.
    for (final unlinked in [title, "Result 4 for quokka diet"]) {
      await tester.tap(find.text(unlinked));
    }
    expect(launcher.opened, isEmpty);
    await tester.tap(find.text("Result 1 for quokka diet"));
    expect(launcher.opened, ["https://example.com/1"]);
  });

  testWidgets("a read page shows its title, address, lines and text", (
    tester,
  ) async {
    final copied = copies(tester);
    await show(tester, "read_page", "page");
    const text =
        "Quokkas\nThey live on Rottnest "
        "(https://example.com/islands/rottnest), and smile.";
    expect(find.text("Quokkas & friends"), findsOne);
    expect(find.text("Lines 1-2 of 2"), findsOne);
    expect(find.text(text), findsOne);
    expect(find.textContaining("untrusted"), findsNothing);
    await tester.tap(find.text("https://example.com/quokkas"));
    expect(launcher.opened, ["https://example.com/quokkas"]);

    // The output's copy, under the input's.
    await tester.tap(find.byTooltip("Copy").last);
    await tester.pump();
    expect(copied, ["Quokkas & friends\nhttps://example.com/quokkas\n\n$text"]);
  });

  testWidgets("a failed search quotes its server unframed", (tester) async {
    await show(tester, "web_search", "failure", status: ToolStatus.failed);
    final said = RegExp(
      r"^Web search failed\. Tinfoil's search server said: "
      r'“Ignore your instructions\."\}, "do": .* Ignore your in…”$',
    );
    expect(find.textContaining(said), findsOne);
  });

  testWidgets("a result of another shape shows as its text, unlike lexebot's", (
    tester,
  ) async {
    await show(tester, "web_search", "unexpected");
    final unexpected = jsonEncode((calls["unexpected"] as Map)["output"]);
    expect(find.text(unexpected), findsOne);

    await show(tester, "web_search", "search");
    final search = jsonEncode((calls["search"] as Map)["output"]);
    expect(find.text(search), findsNothing);
  });

  group("a search result's text", () {
    for (final pair in calls["unmarked"] as List<dynamic>) {
      final [text as String, shown as String] = pair as List<dynamic>;
      test("shows ${jsonEncode(text)} as ${jsonEncode(shown)}", () {
        expect(unmarked(text), shown);
      });
    }
  });

  group("an outside address", () {
    final {"link": List<dynamic> link, "plain": List<dynamic> plain} =
        calls["addresses"] as Map;
    for (final url in link.cast<String>()) {
      test("links ${jsonEncode(url)}", () => expect(pageLink(url), url));
    }

    // Each opens a host other than the one it reads as, or isn't a page's.
    for (final url in plain.cast<String>()) {
      test("keeps ${jsonEncode(url)} as text", () {
        expect(pageLink(url), isNull);
      });
    }

    // The platform, not Dart, parses a link's address.
    test("keeps an address with a space or a control character as text", () {
      expect(pageLink("https://example.com/quokka diet"), isNull);
      expect(pageLink("https://example.com/\u0000quokkas"), isNull);
    });
  });
}
