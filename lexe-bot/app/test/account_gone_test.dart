// What the app keeps of an account once its session on this device ends:
// every draft and its files, a new chat's too, and the pictures kept. A
// sign-out ends it, as the account's deletion or reset does; so does a new
// account's recovery code, or another account opened here. A lock keeps it
// all.

import 'dart:typed_data' show Uint8List;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AttachmentView,
        ChatsUpdate,
        ErrorKind,
        ErrorView,
        LockedSessionView,
        OpenElsewhereSessionView,
        RecoveryCodeSessionView,
        SessionUpdate,
        SignedOutSessionView;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/store.dart' show AttachedFile;

import 'fixtures.dart';

const SessionUpdate signedOut = SessionUpdate(
  session: SignedOutSessionView(signUpUnfinished: false),
);

const AttachmentView picture = AttachmentView(
  hash: "h",
  name: "shot.png",
  mediaType: "image/png",
  size: 1,
);

/// Signed in, with text and a file in chat a's composer and a new chat's,
/// and a picture kept.
Future<TestStore> withDrafts() async {
  final t = TestStore()..signIn();
  t.answerDownload = (_) async => Uint8List(1);
  t.store.drafts
    ..["a"] = "Half a thought"
    ..[""] = "A new idea";
  for (final draft in ["a", ""]) {
    await t.store.attach(
      draft,
      name: "notes.txt",
      size: 5,
      mediaType: "text/plain",
      read: () async => Uint8List(5),
    );
  }
  await t.store.picture(picture);
  return t;
}

/// Expects the drafts of [withDrafts] kept, with their files and picture.
Future<void> expectKept(TestStore t) async {
  expect(t.store.drafts, {"a": "Half a thought", "": "A new idea"});
  for (final draft in ["a", ""]) {
    expect(t.store.files(draft).value.single.state, isA<AttachedFile>());
  }
  await t.store.picture(picture);
  expect(t.downloaded, ["h"]);
}

/// Expects every draft forgotten, with its files, and the picture.
Future<void> expectForgotten(TestStore t) async {
  expect(t.store.drafts, isEmpty);
  expect(t.store.files("a").value, isEmpty);
  expect(t.store.files("").value, isEmpty);
  await t.store.picture(picture);
  expect(t.downloaded, ["h", "h"]);
}

void main() {
  test("a lock keeps every draft, and a sign-out forgets them", () async {
    final t = await withDrafts();
    // The client lists no chats while the account is locked.
    t
      ..apply(
        SessionUpdate(session: LockedSessionView(account: readyAccount.number)),
      )
      ..apply(const ChatsUpdate(chats: []));
    await expectKept(t);

    t.signIn();
    t.apply(signedOut);
    await expectForgotten(t);
  });

  test("the account deleted or reset is forgotten as at a sign-out", () async {
    for (final kind in [ErrorKind.accountDeleted, ErrorKind.accountReset]) {
      final t = await withDrafts();
      final error = ErrorView(kind: kind, message: "It's gone.");
      t.apply(
        SessionUpdate(
          session: SignedOutSessionView(error: error, signUpUnfinished: false),
        ),
      );
      await expectForgotten(t);
    }
  });

  test("another account opened here forgets the first's", () async {
    final t = await withDrafts();
    // Another client on the device holds it meanwhile, and signs in to
    // another account before this one takes it back.
    t.apply(const SessionUpdate(session: OpenElsewhereSessionView()));
    await expectKept(t);
    t.apply(
      const SessionUpdate(session: LockedSessionView(account: "9876 543 210")),
    );
    await expectForgotten(t);
  });

  test("a new account's recovery code forgets the open one's, under its "
      "number too", () async {
    final t = await withDrafts();
    // As a reset from a mailed link makes, in place of the open account.
    t.apply(
      SessionUpdate(
        session: RecoveryCodeSessionView(
          account: readyAccount.number,
          code: "ABCD EFGH IJKL MNOP QRST UVWX YZ23 4567",
        ),
      ),
    );
    await expectForgotten(t);
  });

  test("drafts carried over an update stay with the account that opens, and "
      "go if none does", () {
    // As a restart into an update gives the store its drafts.
    final opened = TestStore();
    opened.store.drafts[""] = "A new idea";
    opened.apply(
      SessionUpdate(session: LockedSessionView(account: readyAccount.number)),
    );
    expect(opened.store.drafts, {"": "A new idea"});

    final none = TestStore();
    none.store.drafts[""] = "A new idea";
    none.apply(signedOut);
    expect(none.store.drafts, isEmpty);
  });
}
