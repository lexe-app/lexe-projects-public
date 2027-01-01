import 'dart:io' show Directory, File;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/route/chat.dart' show ChatPane;
import 'package:lexe_bot/send_key.dart' show SendKey, SendKeyScope, SendWith;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/blocks.dart' show EditMessage;
import 'package:lexe_bot/widget/composer.dart' show Composer;

import 'fixtures.dart' show TestStore, userBlock;
import 'settings_fixture.dart'
    show back, overviewSettings, press, row, settingsEntry;

const desktops = TargetPlatformVariant({
  TargetPlatform.macOS,
  TargetPlatform.windows,
  TargetPlatform.linux,
});
const phones = TargetPlatformVariant({
  TargetPlatform.android,
  TargetPlatform.iOS,
});

/// Each Enter, by the keys held with it, and whether it sends under each
/// choice.
const presses = [
  (LogicalKeyboardKey.enter, <LogicalKeyboardKey>[], true, false),
  (LogicalKeyboardKey.numpadEnter, <LogicalKeyboardKey>[], true, false),
  (LogicalKeyboardKey.enter, [LogicalKeyboardKey.metaLeft], true, true),
  (LogicalKeyboardKey.enter, [LogicalKeyboardKey.controlLeft], true, true),
  (LogicalKeyboardKey.numpadEnter, [LogicalKeyboardKey.metaLeft], true, true),
  (LogicalKeyboardKey.enter, [LogicalKeyboardKey.shiftLeft], false, false),
  (
    LogicalKeyboardKey.enter,
    [LogicalKeyboardKey.shiftLeft, LogicalKeyboardKey.metaLeft],
    false,
    false,
  ),
];

/// Presses `key` with `held` down. Whether the app took it; if not, the
/// system's text input gets it, which breaks the line.
Future<bool> pressKey(
  WidgetTester tester,
  LogicalKeyboardKey key, [
  List<LogicalKeyboardKey> held = const [],
]) async {
  for (final modifier in held) {
    await tester.sendKeyDownEvent(modifier);
  }
  final taken = await tester.sendKeyEvent(key);
  for (final modifier in held) {
    await tester.sendKeyUpEvent(modifier);
  }
  await tester.pump();
  return taken;
}

/// Chat `a`, its message "Hi" being edited if `edits`, and the field of the
/// box under test.
Future<(TestStore, Finder)> pumpBox(
  WidgetTester tester,
  SendKey sendKey, {
  required bool edits,
}) async {
  final t = TestStore()..signIn();
  t.openChat([userBlock("1", "Hi")]);
  await tester.pumpWidget(
    SendKeyScope(
      sendKey: sendKey,
      child: MaterialApp(
        key: UniqueKey(),
        theme: LxTheme.light(),
        home: Scaffold(body: ChatPane(store: t.store)),
      ),
    ),
  );
  if (edits) {
    await tester.longPress(find.text("Hi"));
    await tester.pumpAndSettle();
    await tester.tap(find.text("Edit message"));
    await tester.pumpAndSettle();
  }
  final field = find.descendant(
    of: find.byType(edits ? EditMessage : Composer),
    matching: find.byType(TextField),
  );
  await tester.showKeyboard(field);
  return (t, field);
}

/// The texts sent, or sent as an edit.
List<String> sent(TestStore t) => [
  for (final intent in t.dispatched)
    if (intent case rs.SendIntent(:final text) || rs.EditIntent(:final text))
      text,
];

const appearance = rs.SettingsRow(
  item: rs.AppearanceSettingsItem(),
  label: "Appearance",
);
const sendWith = rs.SettingsRow(
  item: rs.SendWithSettingsItem(),
  label: "Send with",
);

/// The whole app, in its Settings.
Future<void> pumpSettings(WidgetTester tester, {SendKey? sendKey}) async {
  final t = TestStore()
    ..signIn()
    ..apply(overviewSettings(rows: [appearance, sendWith]));
  await tester.pumpWidget(LexeBotApp(store: t.store, sendKey: sendKey));
  await tester.pump();
  await press(tester, settingsEntry);
}

void main() {
  late Directory dataDir;
  setUp(() => dataDir = Directory.systemTemp.createTempSync("send_key"));
  tearDown(() => dataDir.deleteSync(recursive: true));

  File kept() => File("${dataDir.path}/send_with");

  test("keeps the key chosen in the data directory", () {
    expect(SendKey.open(dataDir.path).value, SendWith.enter);

    SendKey.open(dataDir.path).choose(SendWith.modEnter);
    expect(kept().readAsStringSync(), "modEnter");
    expect(SendKey.open(dataDir.path).value, SendWith.modEnter);

    // Enter is the default, which keeps nothing.
    SendKey.open(dataDir.path).choose(SendWith.enter);
    expect(kept().existsSync(), isFalse);

    kept().writeAsStringSync("space");
    expect(SendKey.open(dataDir.path).value, SendWith.enter);
  });

  for (final edits in [false, true]) {
    final box = edits ? "the edit of a sent message" : "the message box";
    for (final choice in SendWith.values) {
      testWidgets("$box sends by the key chosen, ${choice.name}", (
        tester,
      ) async {
        for (final (key, held, byEnter, byModEnter) in presses) {
          // The test framework has no number pad on Windows.
          if (key == LogicalKeyboardKey.numpadEnter &&
              defaultTargetPlatform == TargetPlatform.windows) {
            continue;
          }
          final sends = choice == SendWith.enter ? byEnter : byModEnter;
          final why = "${[...held, key].map((key) => key.keyLabel)}";
          final (t, field) = await pumpBox(
            tester,
            SendKey(choice),
            edits: edits,
          );
          await tester.enterText(field, "Hello");
          expect(await pressKey(tester, key, held), sends, reason: why);
          expect(sent(t), sends ? ["Hello"] : isEmpty, reason: why);
        }
      }, variant: desktops);

      testWidgets("$box leaves a composing Enter alone, ${choice.name}", (
        tester,
      ) async {
        final (t, _) = await pumpBox(tester, SendKey(choice), edits: edits);
        tester.testTextInput.updateEditingValue(
          const TextEditingValue(
            text: "にほん",
            selection: TextSelection.collapsed(offset: 3),
            composing: TextRange(start: 0, end: 3),
          ),
        );
        await tester.pump();
        for (final held in [
          <LogicalKeyboardKey>[],
          [LogicalKeyboardKey.metaLeft],
        ]) {
          await pressKey(tester, LogicalKeyboardKey.enter, held);
          expect(sent(t), isEmpty);
        }
      }, variant: desktops);

      testWidgets("$box sends by no key on a phone, ${choice.name}", (
        tester,
      ) async {
        for (final (key, held, _, _) in presses) {
          final (t, field) = await pumpBox(
            tester,
            SendKey(choice),
            edits: edits,
          );
          await tester.enterText(field, "Hello");
          await pressKey(tester, key, held);
          expect(sent(t), isEmpty);
        }
      }, variant: phones);
    }
  }

  testWidgets("Send's tooltip names the key chosen, at once", (tester) async {
    final apple = defaultTargetPlatform == TargetPlatform.macOS;
    final sendKey = SendKey(SendWith.enter);
    await pumpBox(tester, sendKey, edits: false);
    expect(find.byTooltip(apple ? "Send (Return)" : "Send (Enter)"), findsOne);
    sendKey.choose(SendWith.modEnter);
    await tester.pump();
    expect(
      find.byTooltip(apple ? "Send (Cmd+Return)" : "Send (Ctrl+Enter)"),
      findsOne,
    );
  }, variant: desktops);

  testWidgets("is chosen in Settings, after Appearance, and kept", (
    tester,
  ) async {
    final apple = defaultTargetPlatform == TargetPlatform.macOS;
    final mod = apple ? "Cmd+Enter" : "Ctrl+Enter";
    await pumpSettings(tester, sendKey: SendKey.open(dataDir.path));
    expect(
      tester.getTopLeft(find.text("Send with")).dy,
      greaterThan(tester.getTopLeft(find.text("Appearance")).dy),
    );
    Finder value(String text) =>
        find.descendant(of: row("Send with"), matching: find.text(text));
    expect(value("Enter"), findsOne);

    await press(tester, row("Send with"));
    expect(find.text("Enter"), findsOne);
    await press(tester, find.text(mod));
    expect(kept().readAsStringSync(), "modEnter");
    await press(tester, back);
    expect(value(mod), findsOne);

    await press(tester, row("Send with"));
    await press(tester, find.text("Enter"));
    expect(kept().existsSync(), isFalse);
    await press(tester, back);
    expect(value("Enter"), findsOne);
  }, variant: desktops);

  testWidgets("has no setting on a phone", (tester) async {
    await pumpSettings(tester);
    expect(find.text("Appearance"), findsOne);
    expect(find.text("Send with"), findsNothing);
  }, variant: phones);
}
