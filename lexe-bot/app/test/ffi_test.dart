// The bindings, over the real core, which Flutter's build hook builds.

import 'dart:async' show unawaited;

import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/app_rs.dart'
    show
        AppClient,
        FailedCallException,
        FailedOpenException,
        checkPassword,
        initLogs,
        nextLogs;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        BlocksUpdate,
        ChatsUpdate,
        OpenChatIntent,
        ReadySessionView,
        SessionUpdate,
        SettingsUpdate,
        Update;
import 'package:flutter_test/flutter_test.dart';

void main() {
  /// The client's batches of updates, in order, until `done` holds of one.
  Future<List<Update>> until(
    AppClient client,
    bool Function(Update) done,
  ) async {
    final updates = <Update>[];
    while (!updates.any(done)) {
      updates.addAll(await client.nextUpdates());
    }
    return updates;
  }

  test("the fake sends its views and takes intents", () async {
    final client = AppClient.fake(scenario: "signed_in", takesPayment: true);
    addTearDown(client.dispose);

    final updates = await until(
      client,
      (update) => update is ChatsUpdate && update.chats.isNotEmpty,
    );
    final chats = updates.whereType<ChatsUpdate>().last.chats;
    expect(chats.map((chat) => chat.title), contains("Weekly report"));

    // Opening a chat sends its blocks.
    client.dispatch(intent: OpenChatIntent(chat: chats.first.id));
    await until(
      client,
      (update) => update is BlocksUpdate && update.blocks.isNotEmpty,
    );
  });

  test(
    "closing ends a pending call for updates, and every later one",
    () async {
      final client = AppClient.fake(scenario: "signed_in", takesPayment: true);
      addTearDown(client.dispose);
      // Takes the views as they were, then those the fake's start changed,
      // which end with the settings. Unasked, it sends nothing more, so the
      // next call waits.
      await until(
        client,
        (update) => update is SettingsUpdate && update.settings != null,
      );
      var returned = false;
      final pending = client.nextUpdates();
      unawaited(pending.then((_) => returned = true));
      await Future<void>.delayed(const Duration(milliseconds: 100));
      expect(returned, isFalse);

      client.close();
      expect(await pending, isEmpty);
      expect(await client.nextUpdates(), isEmpty);
    },
  );

  test("a file crosses as bytes each way, and a failed call throws", () async {
    final client = AppClient.fake(scenario: "signed_in", takesPayment: true);
    addTearDown(client.dispose);
    await until(
      client,
      (update) => update is SessionUpdate && update.session is ReadySessionView,
    );

    final data = Uint8List.fromList([1, 2, 3]);
    final attached = await client.attach(
      name: "notes.txt",
      mediaType: "text/plain",
      data: data,
    );
    expect(attached.attachment.size, 3);
    expect(await client.download(hash: attached.attachment.hash), data);
    await expectLater(
      client.download(hash: "no such hash"),
      throwsA(isA<FailedCallException>()),
    );
  });

  test("a client of no such scenario fails to open", () {
    expect(
      () => AppClient.fake(scenario: "no_such_scenario", takesPayment: true),
      throwsA(
        isA<FailedOpenException>().having(
          (e) => e.error.message,
          "message",
          contains("no scenario"),
        ),
      ),
    );
  });

  test("pulls Rust's log lines, once they are started", () async {
    initLogs(rustLog: "info");
    final client = AppClient.fake(scenario: "signed_in", takesPayment: true);
    addTearDown(client.dispose);

    final lines = <String>[];
    while (!lines.any((line) => line.contains("Started the fake"))) {
      lines.addAll(await nextLogs());
    }
    expect(
      lines,
      contains(
        matches(
          RegExp(
            r"^\d+\.\d{6} R  INFO lexe_bot_app_rs::ffi: Started the fake "
            r"scenario=SignedIn$",
          ),
        ),
      ),
    );
  });

  test("checks a new password as the core does", () async {
    expect(
      (await checkPassword(password: "password12", email: null))?.message,
      contains("weak"),
    );
    expect(
      await checkPassword(
        password: "a long and unusual passphrase",
        email: null,
      ),
      isNull,
    );
  });
}
