import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show SystemChannels;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/store.dart' show ClientStore;

import 'fake.dart' show drawUntil, startFake, until, untilShown;
import 'settings_fixture.dart' show back, openSettingsForTest, press, row;

const _home = "Work laptop";
const _removed = "$_home removed.";
const _error = "lexe.bot couldn't remove the computer. Try again.";
final _dialog = find.widgetWithText(AlertDialog, "Remove $_home?");

Future<ClientStore> _openRemoval(WidgetTester tester, String scenario) async {
  final store = (await tester.runAsync(() async {
    final store = startFake(scenario);
    await until(() => store.settings.value?.overview != null);
    return store;
  }))!;
  await openSettingsForTest(tester, store, size: const Size(390, 844));
  await press(tester, row(_home));
  await press(tester, find.text("Remove this home"));
  return store;
}

Future<void> _remove(WidgetTester tester) async {
  final field = find.descendant(of: _dialog, matching: find.byType(TextField));
  await tester.enterText(field, _home);
  await tester.pump();
  await tester.tap(find.widgetWithText(FilledButton, "Remove"));
  await tester.pump();
}

void main() {
  testWidgets("returns to the top of Settings and announces a removed home", (
    tester,
  ) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(supportsAnnounce: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);

    final announced = <(String, bool)>[];
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockDecodedMessageHandler<Object?>(
      SystemChannels.accessibility,
      (message) async {
        final event = message! as Map<Object?, Object?>;
        if (event["type"] == "announce") {
          final line =
              (event["data"]! as Map<Object?, Object?>)["message"]! as String;
          final focus = FocusManager.instance.primaryFocus?.context?.widget;
          final headingFocused = find
              .ancestor(
                of: find.text("Settings"),
                matching: find.byWidgetPredicate(
                  (widget) => identical(widget, focus),
                ),
              )
              .evaluate()
              .isNotEmpty;
          announced.add((line, headingFocused));
        }
        return null;
      },
    );
    addTearDown(
      () => messenger.setMockDecodedMessageHandler(
        SystemChannels.accessibility,
        null,
      ),
    );

    await _openRemoval(tester, "signed_in");
    await _remove(tester);
    await drawUntil(
      tester,
      () => _dialog.evaluate().isEmpty,
      what: "the removal dialog to close",
    );
    await tester.pumpAndSettle();
    await untilShown(tester, find.text(_removed).hitTestable());
    expect(_dialog, findsNothing);
    expect(back, findsNothing);
    expect(find.widgetWithText(InkWell, _home), findsNothing);
    expect(find.text("Agent").hitTestable(), findsOneWidget);
    expect(announced, [(_removed, true)]);
  });

  testWidgets("keeps the home detail and dialog open after removal fails", (
    tester,
  ) async {
    await _openRemoval(tester, "delete_fails");
    await _remove(tester);
    await untilShown(
      tester,
      find.descendant(of: _dialog, matching: find.text(_error)),
    );
    expect(back, findsOneWidget);
    expect(find.text(_removed), findsNothing);
    expect(
      tester
          .widget<FilledButton>(find.widgetWithText(FilledButton, "Remove"))
          .onPressed,
      isNotNull,
    );
  });

  testWidgets("keeps the home detail open after removal elsewhere", (
    tester,
  ) async {
    final store = await _openRemoval(tester, "signed_in");
    final home = store.homes.value.firstWhere((home) => home.name == _home);
    store.dispatch(rs.DeleteHomeIntent(home: home.id, name: _home));
    await untilShown(tester, find.text("Home unavailable"));
    await tester.pumpAndSettle();
    expect(_dialog, findsNothing);
    expect(back, findsOneWidget);
    expect(find.text(_removed), findsNothing);
  });
}
