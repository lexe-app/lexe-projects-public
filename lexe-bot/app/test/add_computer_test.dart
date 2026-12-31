// "Add a computer": what it says first, the steps, then each state of the
// flow as the core shows it, and the intents its controls send.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AccountView,
        ApproveAttachIntent,
        AskingAttachState,
        AttachState,
        ErrorKind,
        ErrorView,
        ExpiredAttachState,
        FailedAttachState,
        FileCache,
        LiveSyncState,
        OpenAttachIntent,
        ReadySessionView,
        SessionUpdate,
        SyncView,
        WaitingAttachState;
import 'package:app_rs_dart/ffi/lexe_bot_client.dart' as rs;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/store.dart' show RemoteServer;

import 'fixtures.dart' show TestStore, readyAccount;
import 'settings_fixture.dart' show openSettingsForTest, overviewSettings;

/// The account, ready, with the flow `attach`.
SessionUpdate attaching(AttachState attach) => SessionUpdate(
  session: ReadySessionView(
    account: AccountView(
      number: readyAccount.number,
      emailRefused: false,
      changingPassword: false,
      noRecoveryCode: false,
      fileCache: FileCache.mb100,
      modelConsent: true,
      sendsFeedback: true,
      erases: false,
      erasesEntries: false,
      sync_: const SyncView(
        state: LiveSyncState(),
        withheld: 0,
        forged: 0,
        firstSync: false,
      ),
      attach: attach,
    ),
  ),
);

void main() {
  testWidgets("shows the steps, then what the computer asks", (tester) async {
    // Tall enough for the whole page, as a list builds only what shows.
    tester.view.physicalSize = const Size(800, 1200);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final test = TestStore()..signIn();
    void show(AttachState attach) => test.apply(attaching(attach));
    test.apply(
      overviewSettings(
        rows: const [
          rs.SettingsRow(
            item: rs.AddComputerSettingsItem(),
            label: "Add a computer",
          ),
        ],
      ),
    );
    await openSettingsForTest(tester, test.store, setting: "Add a computer");

    // What the two words mean, before the steps.
    expect(
      find.textContaining("Adding a computer links the computer"),
      findsOneWidget,
    );
    expect(find.textContaining("Pairing lets one of your"), findsOneWidget);

    // The fake's installer stands in as staging's.
    expect(find.text("1. On the computer, run:"), findsOneWidget);
    expect(
      find.text("curl -fsSL https://staging.lexe.bot/releases/install.sh | sh"),
      findsOneWidget,
    );
    const login = "lexebot login --backend https://staging.lexe.bot";
    expect(find.text(login), findsOneWidget);

    const link = "https://staging.lexe.bot/add#AAAAAAAAAAAAAAAAAAAAAA";
    await tester.enterText(find.byType(TextField), link);
    await tester.pump();
    await tester.tap(find.text("Continue"));
    await tester.pump();
    expect(test.dispatched.last, const OpenAttachIntent(link: link));

    show(const AskingAttachState(name: "Studio desktop"));
    await tester.pump();
    expect(find.textContaining("Pairing lets one of your"), findsNothing);
    expect(find.text("Add this computer to your account?"), findsOneWidget);
    expect(find.text("Studio desktop"), findsOneWidget);
    await tester.tap(find.text("Add this computer"));
    expect(test.dispatched.last, const ApproveAttachIntent());

    show(const WaitingAttachState(name: "Studio desktop"));
    await tester.pump();
    expect(
      find.text(
        "Now look at the computer, which shows your account number, 1234 567 "
        "894. If the number matches, type yes there.",
      ),
      findsOneWidget,
    );

    show(const ExpiredAttachState());
    await tester.pump();
    expect(
      find.text(
        "This link is invalid or has expired. Run $login again on the "
        "computer.",
      ),
      findsOneWidget,
    );
  });

  testWidgets("says why the core refused a computer, in its words", (
    tester,
  ) async {
    final test = TestStore()..signIn();
    test.apply(
      overviewSettings(
        rows: const [
          rs.SettingsRow(
            item: rs.AddComputerSettingsItem(),
            label: "Add a computer",
          ),
        ],
      ),
    );
    await openSettingsForTest(tester, test.store, setting: "Add a computer");

    // As the core refuses a computer whose lexebot is too old.
    // Its owner: the client's an_outdated_lexebot_is_refused_in_these_words.
    const message = "Update lexebot on that computer, then try again.";
    const error = ErrorView(kind: ErrorKind.other, message: message);
    test.apply(attaching(const FailedAttachState(error: error)));
    await tester.pump();
    expect(find.text(message), findsOneWidget);
    expect(find.text("Done"), findsOneWidget);
  });

  testWidgets("names production's backend, as its installer does", (
    tester,
  ) async {
    const origin = "https://app.lexe.bot";
    final test = TestStore(server: const RemoteServer(origin))..signIn();
    test.apply(
      overviewSettings(
        rows: const [
          rs.SettingsRow(
            item: rs.AddComputerSettingsItem(),
            label: "Add a computer",
          ),
        ],
      ),
    );
    await openSettingsForTest(tester, test.store, setting: "Add a computer");

    const install = "curl -fsSL $origin/releases/install.sh | sh";
    expect(find.text(install), findsOneWidget);
    expect(find.text("lexebot login --backend $origin"), findsOneWidget);
  });
}
