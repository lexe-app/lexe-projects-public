// The App Store's storefront, as the app reads it from StoreKit, here
// played by a mock of its channel.

import 'dart:async' show Completer;

import 'package:flutter/services.dart' show MethodChannel, PlatformException;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/storefront.dart' as storefront;

const channel = MethodChannel("lexe.bot/storefront");

/// StoreKit, as `answer` plays it: how many times it was asked.
int Function() storeKit(
  WidgetTester tester,
  Future<String?> Function() answer,
) {
  var asked = 0;
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (
    call,
  ) {
    expect(call.method, "country");
    asked++;
    return answer();
  });
  addTearDown(
    () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      channel,
      null,
    ),
  );
  return () => asked;
}

/// StoreKit in `country`'s store.
int Function() inStore(WidgetTester tester, String country) =>
    storeKit(tester, () async => country);

void main() {
  group("the storefront", () {
    testWidgets("is the United States' only when StoreKit says USA", (
      tester,
    ) async {
      inStore(tester, "USA");
      expect(await storefront.inUnitedStates(), isTrue);
      inStore(tester, "CAN");
      expect(await storefront.inUnitedStates(), isFalse);
      inStore(tester, "usa");
      expect(await storefront.inUnitedStates(), isFalse);
    });

    testWidgets("is another without an answer: none, an error, no channel, "
        "or none within a second", (tester) async {
      storeKit(tester, () async => null);
      expect(await storefront.inUnitedStates(), isFalse);
      storeKit(tester, () async => throw PlatformException(code: "failed"));
      expect(await storefront.inUnitedStates(), isFalse);
      // No plugin on the channel: an empty reply. Without a mock, the call
      // would go to the engine, whose reply a widget test never waits for.
      tester.binding.defaultBinaryMessenger.setMockMessageHandler(
        channel.name,
        (_) async => null,
      );
      expect(await storefront.inUnitedStates(), isFalse);

      final silent = Completer<String?>();
      storeKit(tester, () => silent.future);
      var answered = false;
      final answer = storefront.inUnitedStates()
        ..then((_) => answered = true).ignore();
      await tester.pump(const Duration(milliseconds: 999));
      expect(answered, isFalse);
      await tester.pump(const Duration(milliseconds: 1));
      expect(await answer, isFalse);
      // A late answer changes nothing.
      silent.complete("USA");
    });
  });
}
