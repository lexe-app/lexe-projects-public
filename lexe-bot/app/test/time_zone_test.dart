// The device's time zone, which each message carries: the app tells the
// client at start, and again on each return to it.

import 'package:app_rs_dart/ffi/app_rs.dart' as app_rs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show SetTimeZoneIntent;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;

import 'fixtures.dart';

void main() {
  testWidgets("tells the client the zone at start and on each return", (
    tester,
  ) async {
    final t = TestStore()..signIn();
    await tester.pumpWidget(LexeBotApp(store: t.store));
    await tester.pump();
    List<String?> told() =>
        t.dispatched.whereType<SetTimeZoneIntent>().map((i) => i.tz).toList();
    final zone = app_rs.localTimeZone();
    expect(told(), [zone]);

    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await tester.pump();
    expect(told(), [zone, zone]);
  });
}
