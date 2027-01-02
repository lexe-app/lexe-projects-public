// What the app tells the phone's runner, here played by a mock of its
// channel: to hide the app's screen in the app switcher while an incognito
// chat exists.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show EndIncognitoIntent, LockIntent, OpenChatIntent, SignOutIntent;
import 'package:flutter/services.dart' show MethodChannel;
import 'package:flutter/widgets.dart' show SizedBox;
import 'package:flutter_test/flutter_test.dart';

import 'incognito_client.dart' show IncognitoClient;
import 'incognito_test.dart' show largePhone, onPhone, pumpApp, start;

const _channel = MethodChannel("lexe.bot/app_switcher");

/// The runner, which notes what it is told.
List<Object?> _runner(WidgetTester tester) {
  final messenger = tester.binding.defaultBinaryMessenger;
  final told = <Object?>[];
  messenger.setMockMethodCallHandler(_channel, (call) async {
    told.add(call.method == "hide" ? call.arguments : call);
    return null;
  });
  addTearDown(() => messenger.setMockMethodCallHandler(_channel, null));
  return told;
}

/// Ends the oldest of `client`'s incognito chats.
Future<void> _endOne(WidgetTester tester, IncognitoClient client) async {
  client.t.store.dispatch(EndIncognitoIntent(chat: client.held.first.id));
  await tester.pumpAndSettle();
}

Future<IncognitoClient> _pumpPhone(WidgetTester tester) =>
    pumpApp(tester, size: largePhone);

void main() {
  testWidgets("hides the screen from the first incognito chat's start to the "
      "last one's end", (tester) async {
    final told = _runner(tester);
    final client = await pumpApp(tester);
    await start(tester);
    expect(client.held, hasLength(1));
    expect(told, [true]);

    await start(tester);
    expect(client.held, hasLength(2));
    await _endOne(tester, client);
    expect(client.held, hasLength(1));
    expect(told, [true]);

    await _endOne(tester, client);
    expect(client.t.store.hasIncognito, isFalse);
    expect(told, [true, false]);

    await start(tester);
    expect(told, [true, false, true]);
  }, variant: onPhone);

  testWidgets("says nothing with no incognito chat", (tester) async {
    final told = _runner(tester);
    final client = await _pumpPhone(tester);
    client.t.store.dispatch(const OpenChatIntent(chat: "a"));
    await tester.pumpAndSettle();
    expect(client.t.store.chat.value?.id, "a");
    client.t.store.dispatch(const LockIntent());
    await tester.pumpAndSettle();
    expect(find.text("Unlock"), findsWidgets);
    expect(told, isEmpty);
  }, variant: onPhone);

  for (final (how, leave) in const [
    ("a lock", LockIntent()),
    ("a sign-out", SignOutIntent()),
  ]) {
    testWidgets("shows the screen again after $how", (tester) async {
      final told = _runner(tester);
      final client = await _pumpPhone(tester);
      await start(tester);
      expect(told, [true]);
      client.t.store.dispatch(leave);
      await tester.pumpAndSettle();
      expect(client.t.store.hasIncognito, isFalse);
      expect(told, [true, false]);
    }, variant: onPhone);
  }

  testWidgets("shows the screen again once another client takes over", (
    tester,
  ) async {
    final told = _runner(tester);
    await _pumpPhone(tester);
    await start(tester);
    expect(told, [true]);
    await tester.pumpWidget(const SizedBox());
    expect(told, [true, false]);
  }, variant: onPhone);

  testWidgets(
    "does no harm where no runner answers",
    (tester) async {
      // An empty reply, as of an engine with no handler for the channel.
      final messenger = tester.binding.defaultBinaryMessenger;
      var asked = 0;
      messenger.setMockMessageHandler(_channel.name, (_) async {
        asked++;
        return null;
      });
      addTearDown(() => messenger.setMockMessageHandler(_channel.name, null));
      final client = await pumpApp(tester);
      await start(tester);
      await _endOne(tester, client);
      expect(asked, 2);
      expect(tester.takeException(), isNull);
    },
    variant: TargetPlatformVariant.desktop(),
  );
}
