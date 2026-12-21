// The bindings, over the real core, which Flutter's build hook builds.

import 'dart:async' show unawaited;
import 'dart:convert' show base64Decode;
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
        ClosedDesktopScreenEvent,
        FrameDesktopScreenEvent,
        HomeKind,
        HomesUpdate,
        OpenChatIntent,
        Pays,
        ReadySessionView,
        SessionUpdate,
        SettingsUpdate,
        Update;
import 'package:flutter_test/flutter_test.dart';

import 'native_heap.dart' show nativeHeapInUse;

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
    final client = AppClient.fake(scenario: "signed_in", pays: Pays.here);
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
      final client = AppClient.fake(scenario: "signed_in", pays: Pays.here);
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
    final client = AppClient.fake(scenario: "signed_in", pays: Pays.here);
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

  test(
    "feedback crosses with its pictures and chat, and a refusal comes back",
    () async {
      final client = AppClient.fake(scenario: "signed_in", pays: Pays.here);
      addTearDown(client.dispose);
      final updates = await until(
        client,
        (update) => update is ChatsUpdate && update.chats.isNotEmpty,
      );
      final chat = updates.whereType<ChatsUpdate>().last.chats.first;

      // A 1x1 white PNG.
      final png = base64Decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4//8/AAX+"
        "Av4N70a4AAAAAElFTkSuQmCC",
      );
      expect(
        await client.sendFeedback(text: "Hi", pictures: [png], chat: chat.id),
        isNull,
      );

      // The chat's id crosses as it was given.
      final unknown = await client.sendFeedback(
        text: "Hi",
        pictures: const [],
        chat: "no such chat",
      );
      expect(unknown?.message, "no such chat isn't a valid ID");

      final refused = await client.sendFeedback(
        text: "",
        pictures: [
          Uint8List.fromList([1, 2, 3]),
        ],
        chat: null,
      );
      expect(
        refused?.message,
        "Couldn't read screenshot 1 as a picture. Remove it and try again.",
      );
    },
  );

  // uniffi-dart's returned-buffers fixture, which counts the bytes Rust
  // holds, proves that returned buffers are freed, and this test shows that
  // the app's bindings come from a generator with that fix.
  test(
    "a desktop's frames free their buffers once Dart has them",
    () async {
      final client = AppClient.fake(scenario: "desktop_shown", pays: Pays.here);
      addTearDown(client.dispose);
      final homes = await until(
        client,
        (update) =>
            update is HomesUpdate &&
            update.homes.any((home) => home.kind == HomeKind.cloud),
      );
      final home = homes
          .whereType<HomesUpdate>()
          .last
          .homes
          .firstWhere((home) => home.kind == HomeKind.cloud)
          .id;

      /// Opens the desktop, takes its first frame, and closes it.
      Future<Uint8List> frame() async {
        final view = client.desktopView(home: home);
        try {
          while (true) {
            switch ((await view.next()).event) {
              case FrameDesktopScreenEvent(:final pixels):
                return pixels;
              case ClosedDesktopScreenEvent(:final why):
                fail("Closed: $why");
              case _:
            }
          }
        } finally {
          view.close();
          view.dispose();
        }
      }

      // A frame is a whole screen, about 5 MB, so keeping each frame's buffer
      // would hold over 80 MB more of the native heap after these frames.
      // Dart's copies of the pixels live on Dart's heap, outside that count.
      const frames = 16;
      const bound = 8 << 20;
      final first = await frame();
      final pixels = Uint8List.fromList(first);
      await frame();
      final before = nativeHeapInUse();
      for (var i = 0; i < frames; i++) {
        await frame();
      }
      expect(nativeHeapInUse() - before, lessThan(bound));
      // The pixels are Dart's own, unchanged by the frames since.
      expect(first, pixels);
    },
    timeout: const Timeout(Duration(minutes: 2)),
  );

  test("a client of no such scenario fails to open", () {
    expect(
      () => AppClient.fake(scenario: "no_such_scenario", pays: Pays.here),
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
    final client = AppClient.fake(scenario: "signed_in", pays: Pays.here);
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
