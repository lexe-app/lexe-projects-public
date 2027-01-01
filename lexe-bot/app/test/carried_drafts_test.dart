// The drafts that a restart into an update carries on the Mac: they stay
// with the account whose they are, and once the list of chats is complete,
// those of chats it lacks go, as of a chat deleted while the app was closed.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        ChatsUpdate,
        ConnectingSyncState,
        FileCache,
        HomesUpdate,
        LockedSessionView,
        ReadySessionView,
        SessionUpdate,
        SignedOutSessionView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/app.dart' show LexeBotApp;
import 'package:lexe_bot/updater.dart'
    show CarriedDrafts, FakeUpdater, UpdateReady;

import 'fixtures.dart';

/// Chat a's draft, chat b's and a new chat's.
const Map<String, String> drafts = {
  "a": "Half a thought",
  "b": "Pack light",
  "": "A new idea",
};

/// The fixtures' account.
final String mine = readyAccount.number;

/// Another account.
const String other = "9876 543 210";

/// A store that a restart into an update gave [drafts], carried for
/// `account`: none for a file that a build before this one wrote.
TestStore carrying(String? account) {
  final CarriedDrafts carried = (account: account, drafts: drafts);
  return TestStore(carried: carried);
}

/// Ready, for `account`, its sync live.
SessionUpdate ready(String account) => SessionUpdate(
  session: ReadySessionView(
    account: AccountView(
      number: account,
      emailRefused: false,
      changingPassword: false,
      noRecoveryCode: false,
      fileCache: FileCache.mb100,
      modelConsent: true,
      sendsFeedback: true,
      erases: false,
      erasesEntries: false,
      sync_: readyAccount.sync_,
    ),
  ),
);

/// Locked, for `account`.
SessionUpdate locked(String account) =>
    SessionUpdate(session: LockedSessionView(account: account));

/// The list of chats `ids`.
ChatsUpdate listed(List<String> ids) =>
    ChatsUpdate(chats: [for (final id in ids) chatSummary(id, "Chat $id")]);

void main() {
  group("with their account", () {
    testWidgets("another account's first session forgets them all, a new "
        "chat's too, with what an install kept", (tester) async {
      tester.view.physicalSize =
          const Size(1280, 800) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      final t = carrying(mine);
      final updater = FakeUpdater(const UpdateReady(FakeUpdater.version));
      await tester.pumpWidget(LexeBotApp(store: t.store, updater: updater));

      t.apply(ready(other));
      await tester.pump();
      expect(t.store.drafts, isEmpty);
      expect(updater.forgot, 1);
    });

    test("the account's own first session keeps them, locked first or not", () {
      for (final first in [
        [ready(mine)],
        [locked(mine), ready(mine)],
      ]) {
        final t = carrying(mine);
        first.forEach(t.apply);
        t.apply(listed(["a", "b"]));
        expect(t.store.drafts, drafts);
      }
    });

    test("another account's lock forgets them at once", () {
      final t = carrying(mine)..apply(locked(other));
      expect(t.store.drafts, isEmpty);
    });

    test("a first session signed out forgets them", () {
      final t = carrying(mine)
        ..apply(
          const SessionUpdate(
            session: SignedOutSessionView(signUpUnfinished: false),
          ),
        );
      expect(t.store.drafts, isEmpty);
    });

    test("a file from a build before this one names no account, and the "
        "first account to open keeps them", () {
      final t = carrying(null)
        ..apply(ready(other))
        ..apply(listed(["a", "b"]));
      expect(t.store.drafts, drafts);
    });
  });

  group("with a chat deleted meanwhile", () {
    test("once the list is complete, a carried draft of a chat it lacks "
        "goes, and a new chat's stays", () {
      final t = carrying(mine);
      var forgot = 0;
      t.store.onForget((_) => forgot++);

      // The list comes after the session that went live.
      t.apply(ready(mine));
      expect(t.store.drafts, drafts);
      t.apply(listed(["a"]));
      expect(t.store.drafts, {"a": "Half a thought", "": "A new idea"});
      expect(forgot, 1);
    });

    test("a list before the sync is live forgets nothing, as a first "
        "sync's, a rebuilt replica's too, which lists only the chats made "
        "here", () {
      final t = carrying(mine)
        ..apply(syncing(const ConnectingSyncState(), firstSync: true))
        ..apply(listed([]))
        ..apply(const HomesUpdate(homes: homes));
      expect(t.store.drafts, drafts);

      t
        ..apply(ready(mine))
        ..apply(listed(["a", "b"]));
      expect(t.store.drafts, drafts);
    });

    test("whatever update follows a live session finds the list complete", () {
      final t = carrying(mine)
        ..apply(syncing(const ConnectingSyncState()))
        ..apply(listed(["a"]))
        // Live, with the list as it was.
        ..apply(ready(mine))
        ..apply(const HomesUpdate(homes: homes));
      expect(t.store.drafts, {"a": "Half a thought", "": "A new idea"});
    });

    test("while the list is complete, an install carries only a new chat's "
        "draft and those of the chats listed", () {
      final t = carrying(mine)
        ..apply(syncing(const ConnectingSyncState(), firstSync: true))
        ..apply(listed([]));
      expect(t.store.draftsToCarry?.account, mine);
      expect(t.store.draftsToCarry?.drafts, drafts);

      // Live, its list still to come.
      t.apply(ready(mine));
      expect(t.store.draftsToCarry?.drafts, drafts);

      t.apply(listed(["a", "b"]));
      // As no composer can write: the draft of a chat not listed.
      t.store.drafts["c"] = "Not listed";
      expect(t.store.draftsToCarry?.drafts, drafts);

      // Locked, the client lists no chats.
      t
        ..apply(locked(mine))
        ..apply(listed([]));
      expect(t.store.draftsToCarry?.drafts, {...drafts, "c": "Not listed"});
    });
  });
}
