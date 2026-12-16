// The Bitcoin wallet card: the ways to connect a wallet, the flow that
// connects one, and the wallet connected, from hand-made views and from the
// fake's.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        CanView,
        CompletingConnectState,
        ConnectBy,
        ConnectLexeIntent,
        ConnectNwcIntent,
        ConnectState,
        ConnectView,
        ConnectedConnectState,
        CreditsUpdate,
        CreditsView,
        DisconnectWalletIntent,
        DismissConnectIntent,
        ErrorKind,
        ErrorView,
        ExpiredConnectState,
        ExpiredWalletStanding,
        FailedConnectState,
        Intent,
        LexeConnectBy,
        NwcConnectBy,
        NwcWallet,
        OfferView,
        OpenConnectState,
        PasteWalletIntent,
        PastedConnectBy,
        PayMethod,
        PlanAction,
        PlanState,
        PlanView,
        ReadOnlyWalletStanding,
        ReadyWalletStanding,
        RejectedConnectState,
        RenewsBy,
        RetryingWalletStanding,
        RevokedWalletStanding,
        StartingConnectState,
        UnknownWalletStanding,
        WalletKind,
        WalletStanding,
        WalletView;
import 'package:flutter/material.dart' hide Intent;
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/credits.dart'
    show
        connectAgain,
        disconnectNote,
        offersConnect,
        openFlow,
        showsWallet,
        walletLines;
import 'package:lexe_bot/route/credits.dart' show CreditsPage, WalletCard;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxTheme;
import 'package:lexe_bot/widget/qr.dart' show QrCode;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'fake.dart';
import 'fixtures.dart' show RecordingLauncher, TestStore;

/// What the options lead with, but not under "Connect again".
const lead =
    "Connect a Lightning wallet to pay for the plan and top-ups in bitcoin.";

/// Nov 14, 2026, at noon in the local zone.
final now = DateTime(2026, 11, 14, 12);

/// `when`, in unix seconds.
int secs(DateTime when) => when.millisecondsSinceEpoch ~/ 1000;

OfferView offer({bool lexeReadOnly = false}) => OfferView(
  planPrice: r"$25",
  allowance: "5,000 credits",
  topUpMinCents: 1000,
  topUpMin: r"$10",
  topUpDefaultCents: 2500,
  topUpDefault: r"$25",
  topUpMaxCents: 100000,
  topUpMax: r"$1,000",
  lexeReadOnly: lexeReadOnly,
  planFreeMonths: 0,
);

/// Dec 4, 2026, at noon in the local zone, in unix seconds.
final dec4 = secs(DateTime(2026, 12, 4, 12));

CreditsView credits({
  bool on = true,
  WalletView? wallet,
  ConnectView? connect,
  RenewsBy? renewsBy = RenewsBy.card,
  int? paidUntil,
  bool lexeReadOnly = false,
}) => CreditsView(
  balanceMicro: 12345000000,
  balance: "12,345 credits",
  spendable: "17,345 credits",
  outOfCredit: false,
  plan: PlanView(
    name: "lexe.bot",
    state: PlanState.active,
    paidUntil: paidUntil ?? dec4,
    renewsBy: renewsBy,
    method: PayMethod.card,
  ),
  wallet: wallet,
  connect: connect,
  can: CanView(
    plan: PlanAction.manage,
    planBy: const [],
    topUpBy: const [PayMethod.card],
    connectWallet: on,
  ),
  offer: offer(lexeReadOnly: lexeReadOnly),
);

WalletView wallet(
  WalletStanding standing, {
  WalletKind kind = WalletKind.lexe,
  String name = "My Lexe wallet",
  int? expiresAt,
}) => WalletView(
  kind: kind,
  name: name,
  connectedAt: secs(DateTime(2026, 11, 12, 9, 14)),
  expiresAt: expiresAt,
  standing: standing,
);

ConnectView flow(ConnectState state, [ConnectBy by = const LexeConnectBy()]) =>
    ConnectView(by: by, state: state);

void main() {
  group("the wallet's words", () {
    test("shows the card while wallets are on, or one is connected", () {
      expect(showsWallet(credits()), isTrue);
      expect(showsWallet(credits(on: false)), isFalse);
      final ready = wallet(const ReadyWalletStanding());
      expect(showsWallet(credits(on: false, wallet: ready)), isTrue);
    });

    test("offers to connect while no wallet can pay", () {
      expect(offersConnect(credits()), isTrue);
      expect(offersConnect(credits(on: false)), isFalse);
      for (final (standing, offers) in [
        (const ReadyWalletStanding(), false),
        (const RetryingWalletStanding(why: "Empty", at: 0), false),
        (const UnknownWalletStanding(), false),
        (const ReadOnlyWalletStanding(), false),
        (const RevokedWalletStanding(why: ""), true),
        (const ExpiredWalletStanding(), true),
      ]) {
        final connected = credits(wallet: wallet(standing));
        expect(offersConnect(connected), offers, reason: "$standing");
      }
    });

    test("says what the wallet is, since when, and until when", () {
      final ready = wallet(const ReadyWalletStanding(), expiresAt: dec4);
      expect(walletLines(ready, now: now), [
        "Lexe · Connected Nov 12",
        "Its connection ends Dec 4.",
      ]);
      final nwc = wallet(const UnknownWalletStanding(), kind: WalletKind.nwc);
      expect(walletLines(nwc, now: now), [
        "Nostr Wallet Connect · Connected Nov 12",
      ]);
      final other = wallet(const ReadyWalletStanding(), kind: WalletKind.other);
      expect(walletLines(other, now: now), ["Connected Nov 12"]);

      // The kind, unless the name says it already.
      for (final (kind, name) in const [
        (WalletKind.lexe, "lexe"),
        (WalletKind.nwc, "Nostr Wallet Connect"),
      ]) {
        final named = wallet(
          const ReadyWalletStanding(),
          kind: kind,
          name: name,
        );
        expect(walletLines(named, now: now), ["Connected Nov 12"]);
      }
    });

    test("says how a wallet that can't pay stands", () {
      final at = secs(DateTime(2026, 11, 14, 17));
      final retrying = RetryingWalletStanding(why: "Too little to pay", at: at);
      expect(walletLines(wallet(retrying), now: now).skip(1), [
        "Couldn't charge it for the plan. Trying again Nov 14, 5:00 PM.",
        "The wallet said: Too little to pay",
      ]);

      const revoked =
          "This connection was revoked, so lexe.bot can't charge "
          "it. Connect the wallet again to pay with it.";
      const why = RevokedWalletStanding(why: "Revoked in the wallet");
      expect(walletLines(wallet(why), now: now).skip(1), [
        revoked,
        "The wallet said: Revoked in the wallet",
      ]);
      const quiet = RevokedWalletStanding(why: "");
      expect(walletLines(wallet(quiet), now: now).skip(1), [revoked]);

      // An ended connection says when, not when it ends.
      final nov13 = secs(DateTime(2026, 11, 13, 12));
      const expired = ExpiredWalletStanding();
      expect(walletLines(wallet(expired, expiresAt: nov13), now: now), [
        "Lexe · Connected Nov 12",
        "This connection ended on Nov 13. Connect the wallet again to pay "
            "with it.",
      ]);
      expect(walletLines(wallet(expired), now: now).skip(1), [
        "This connection has ended. Connect the wallet again to pay with it.",
      ]);

      const readOnly = ReadOnlyWalletStanding();
      expect(walletLines(wallet(readOnly), now: now).skip(1), [
        "Read only: staging can't charge a Lexe wallet.",
      ]);
    });

    test("says what disconnecting does to a plan the wallet renews", () {
      final byWallet = credits(renewsBy: RenewsBy.wallet);
      expect(
        disconnectNote(byWallet, now: now),
        "The plan then ends on Dec 4 unless you pay another way.",
      );
      final ended = credits(
        renewsBy: RenewsBy.wallet,
        paidUntil: secs(DateTime(2026, 11, 13, 12)),
      );
      expect(
        disconnectNote(ended, now: now),
        "The plan then ends at once unless you pay another way.",
      );
      expect(disconnectNote(credits(), now: now), isNull);
      expect(disconnectNote(credits(renewsBy: null), now: now), isNull);
    });

    test("asks to approve in the wallet's app until the flow ends", () {
      final until = secs(DateTime(2026, 11, 14, 12, 10));
      const link = "nostr+walletauth://wallet.invalid?flow=1";
      List<String> lines(ConnectBy by) =>
          openFlow(by, link, until, now: now).lines;
      const waiting = "Waiting for your approval until 12:10 PM.";
      final lexe = openFlow(const LexeConnectBy(), link, until, now: now);
      expect(lexe.lines, [
        "Scan this with the Lexe app, or open it on this device, and "
            "approve the connection there.",
        waiting,
      ]);
      expect((lexe.qr, lexe.open), (true, "Open in Lexe"));
      const albyGo = NwcConnectBy(wallet: NwcWallet.albyGo);
      expect(
        lines(albyGo).first,
        startsWith("Scan this with Alby Go, or open it"),
      );
      expect(openFlow(albyGo, link, until).open, "Open in wallet");
      for (final by in const [
        NwcConnectBy(wallet: NwcWallet.other),
        NwcConnectBy(),
      ]) {
        expect(lines(by).first, startsWith("Scan this with your wallet, "));
      }
    });

    test("asks to approve on the wallet's page, where its link is one", () {
      final until = secs(DateTime(2026, 11, 14, 12, 10));
      const link = "https://wallet.invalid/apps/new?flow=1";
      const coinos = NwcConnectBy(wallet: NwcWallet.coinos);
      final onPage = openFlow(coinos, link, until, now: now);
      expect(onPage.lines, [
        "Approve the connection on Coinos's page.",
        "Waiting for your approval until 12:10 PM.",
      ]);
      expect((onPage.qr, onPage.open), (false, "Open Coinos"));
      final yours = openFlow(const NwcConnectBy(), link, until);
      expect(
        yours.lines.first,
        "Approve the connection on your wallet's page.",
      );
      expect(yours.open, "Open your wallet");
      // Lexe's link is a page too, which its app opens.
      expect(openFlow(const LexeConnectBy(), link, until).qr, isTrue);
    });

    test("neither shows nor opens a web address that isn't plain", () {
      final until = secs(DateTime(2026, 11, 14, 12, 10));
      for (final link in const [
        "https://coin.example@evil.example/x",
        r"https://coin.example\@evil.example/x",
        "https://coin.example/x y",
        "https:///x",
      ]) {
        for (final by in const [
          NwcConnectBy(wallet: NwcWallet.coinos),
          LexeConnectBy(),
        ]) {
          final flow = openFlow(by, link, until);
          expect(flow.lines, [
            "This connection's link isn't a plain web address, so this app "
                "won't open it.",
          ], reason: link);
          expect((flow.qr, flow.open), (false, null), reason: link);
        }
      }
    });

    test("tries the same connection again, but not a pasted one", () {
      expect(connectAgain(const LexeConnectBy()), const ConnectLexeIntent());
      expect(
        connectAgain(const NwcConnectBy(wallet: NwcWallet.albyGo)),
        const ConnectNwcIntent(wallet: NwcWallet.albyGo),
      );
      expect(connectAgain(const NwcConnectBy()), isNull);
      expect(connectAgain(const PastedConnectBy()), isNull);
    });
  });

  group("the wallet card", () {
    late RecordingLauncher launcher;
    setUp(() {
      launcher = RecordingLauncher();
      UrlLauncherPlatform.instance = launcher;
    });

    /// Shows the card for `credits`, and gives what it sends.
    Future<List<Intent>> show(WidgetTester tester, CreditsView credits) async {
      final sent = <Intent>[];
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: ListView(
              children: [WalletCard(credits: credits, dispatch: sent.add)],
            ),
          ),
        ),
      );
      return sent;
    }

    /// Taps the button labelled `label`, and settles.
    Future<void> tap(WidgetTester tester, String label) async {
      await tester.ensureVisible(find.text(label));
      await tester.tap(find.text(label));
      await tester.pumpAndSettle();
    }

    /// Types `text` into the field, and builds the frame that follows.
    Future<void> type(WidgetTester tester, String text) async {
      await tester.enterText(find.byType(TextField), text);
      await tester.pump();
    }

    testWidgets("offers Lexe, then the NWC wallets as lexe-router's picker "
        "runs them", (tester) async {
      final semantics = tester.ensureSemantics();
      final sent = await show(tester, credits());
      expect(find.text(lead), findsOneWidget);
      expect(
        find.text(
          "A connected wallet lets lexe.bot charge it: for the plan's months "
          "once you pay for the plan with it, and for the top-ups you ask "
          "for. You can limit this with a budget in your wallet. Most wallets "
          "count Lightning fees toward it, so leave a little room.",
        ),
        findsOneWidget,
      );

      // Each in the picker's order; those that approve on their page wait.
      final labels = find
          .descendant(
            of: find.byType(OutlinedButton),
            matching: find.byType(Text),
          )
          .evaluate()
          .map((element) => (element.widget as Text).data)
          .toList();
      expect(labels, ["Lexe", "Alby Go", "Zeus", "Primal", "Other wallet"]);
      expect(find.text("Paste a connection string"), findsNothing);

      // Lexe and Alby Go approve a link.
      await tap(tester, "Lexe");
      await tap(tester, "Alby Go");
      expect(sent, const [
        ConnectLexeIntent(),
        ConnectNwcIntent(wallet: NwcWallet.albyGo),
      ]);
      expect(find.byType(TextField), findsNothing);

      // The others make a string to paste, each under lexe-router's hint.
      final hints = {
        "Zeus":
            "In Zeus, open Tools → Nostr Wallet Connect service, create a "
            "connection and copy it.",
        "Primal":
            "In Primal, open Settings → Wallet → Connected Apps, create a "
            "connection and copy it.",
        "Other wallet":
            "Create a connection for lexe.bot in your wallet and paste it "
            "here.",
      };
      for (final MapEntry(key: label, value: hint) in hints.entries) {
        await tap(tester, label);
        expect(find.text(hint), findsOneWidget, reason: label);
        expect(find.byType(TextField), findsOneWidget, reason: label);
        for (final other in hints.keys) {
          expect(
            tester.getSemantics(find.text(other)),
            isSemantics(isSelected: other == label),
            reason: "$other, with $label picked",
          );
        }
      }
      expect(sent, hasLength(2));

      // A wallet that approves a link closes the field.
      await tap(tester, "Lexe");
      expect(find.byType(TextField), findsNothing);
      semantics.dispose();
    });

    testWidgets("offers Lexe, saying it connects read only, where it does", (
      tester,
    ) async {
      final sent = await show(tester, credits(lexeReadOnly: true));
      expect(
        find.text(
          "A connected wallet lets lexe.bot charge it: for the plan's months "
          "once you pay for the plan with it, and for the top-ups you ask "
          "for. You can limit this with a budget in your wallet. Most wallets "
          "count Lightning fees toward it, so leave a little room. A "
          "Lexe wallet connects read only here, so staging can't charge it.",
        ),
        findsOneWidget,
      );
      await tap(tester, "Lexe");
      expect(sent, const [ConnectLexeIntent()]);
    });

    testWidgets("sends a pasted string, emptied from the field first, and "
        "keeps it nowhere", (tester) async {
      final sent = <Intent>[];
      String? left;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: ListView(
              children: [
                WalletCard(
                  credits: credits(),
                  dispatch: (intent) {
                    // What the field holds as the string is sent.
                    left = tester
                        .widget<TextField>(find.byType(TextField))
                        .controller!
                        .text;
                    sent.add(intent);
                  },
                ),
              ],
            ),
          ),
        ),
      );
      await tap(tester, "Zeus");
      expect(
        find.text(
          "A connection string lets lexe.bot spend from the wallet. It goes "
          "to lexe.bot and is not kept on this device.",
        ),
        findsOneWidget,
      );
      // The wallet is the one picked, not asked for again.
      expect(find.byType(DropdownButtonFormField<NwcWallet>), findsNothing);

      // Hidden as it is typed, and never suggested, corrected or filled in.
      final field = tester.widget<TextField>(find.byType(TextField));
      expect(field.obscureText, isTrue);
      expect(field.autocorrect, isFalse);
      expect(field.enableSuggestions, isFalse);
      expect(field.enableIMEPersonalizedLearning, isFalse);
      expect(field.autofillHints, isNull);

      String typed() =>
          tester.widget<TextField>(find.byType(TextField)).controller!.text;

      // Nothing typed for one wallet carries to another, or past "Cancel".
      const uri = "nostr+walletconnect://test-only";
      await type(tester, uri);
      await tap(tester, "Primal");
      expect(typed(), isEmpty);
      await type(tester, uri);
      await tap(tester, "Cancel");
      expect(find.byType(TextField), findsNothing);
      await tap(tester, "Primal");
      expect(typed(), isEmpty);

      await type(tester, uri);
      await tap(tester, "Connect");
      expect(sent, const [
        PasteWalletIntent(uri: uri, wallet: NwcWallet.primal),
      ]);
      expect(left, isEmpty);
      expect(find.byType(TextField), findsNothing);
    });

    testWidgets("shows a flow as it starts, opens and finishes", (
      tester,
    ) async {
      await show(tester, credits(connect: flow(const StartingConnectState())));
      expect(find.text("Starting…"), findsOneWidget);
      expect(find.text("Lexe"), findsNothing);

      const link = "https://connect.invalid/lexe/test";
      final expiresAt = secs(DateTime.now().add(const Duration(minutes: 10)));
      final open = OpenConnectState(link: link, expiresAt: expiresAt);
      var sent = await show(tester, credits(connect: flow(open)));
      expect(find.byType(QrCode), findsOneWidget);
      for (final line in openFlow(
        const LexeConnectBy(),
        link,
        expiresAt,
      ).lines) {
        expect(find.text(line), findsOneWidget);
      }
      await tap(tester, "Open in Lexe");
      expect(launcher.opened, [link]);
      await tap(tester, "Cancel");
      expect(sent, const [DismissConnectIntent()]);

      // A wallet's own app is "the wallet".
      const albyGo = NwcConnectBy(wallet: NwcWallet.albyGo);
      const nwc = "nostr+walletauth://wallet.invalid?flow=1";
      final inApp = OpenConnectState(link: nwc, expiresAt: expiresAt);
      await show(tester, credits(connect: flow(inApp, albyGo)));
      expect(find.byType(QrCode), findsOneWidget);
      expect(
        find.text(openFlow(albyGo, nwc, expiresAt).lines.first),
        findsOneWidget,
      );
      await tap(tester, "Open in wallet");
      expect(launcher.opened, [link, nwc]);

      // A wallet's page, which a flow started elsewhere opened, has no QR
      // code: the browser goes there.
      const page = "https://wallet.invalid/apps/new?flow=1";
      const coinos = NwcConnectBy(wallet: NwcWallet.coinos);
      final onPage = OpenConnectState(link: page, expiresAt: expiresAt);
      await show(tester, credits(connect: flow(onPage, coinos)));
      expect(find.byType(QrCode), findsNothing);
      for (final line in openFlow(coinos, page, expiresAt).lines) {
        expect(find.text(line), findsOneWidget);
      }
      expect(find.textContaining("Scan this"), findsNothing);
      await tap(tester, "Open Coinos");
      expect(launcher.opened, [link, nwc, page]);

      // One that may go to another host is neither shown nor opened.
      const unsafe = "https://coin.example@evil.example/x";
      final elsewhere = OpenConnectState(link: unsafe, expiresAt: expiresAt);
      await show(tester, credits(connect: flow(elsewhere, coinos)));
      expect(find.byType(QrCode), findsNothing);
      expect(find.textContaining("isn't a plain web address"), findsOneWidget);
      expect(find.text("Open Coinos"), findsNothing);
      expect(find.byType(FilledButton), findsNothing);
      expect(find.text("Cancel"), findsOneWidget);

      await show(
        tester,
        credits(connect: flow(const CompletingConnectState())),
      );
      expect(find.text("Finishing the connection…"), findsOneWidget);

      // Connected, the wallet stands in the flow's place.
      final ready = wallet(const ReadyWalletStanding());
      sent = await show(
        tester,
        credits(wallet: ready, connect: flow(const ConnectedConnectState())),
      );
      expect(find.text("My Lexe wallet"), findsOneWidget);
      expect(find.text("Close"), findsNothing);
      expect(find.text("Lexe"), findsNothing);
    });

    testWidgets("says how a flow ended, and tries it again", (tester) async {
      const albyGo = NwcConnectBy(wallet: NwcWallet.albyGo);
      final cases = <(ConnectState, ConnectBy, List<String>, Intent?)>[
        (
          const RejectedConnectState(why: "Not today"),
          const LexeConnectBy(),
          ["The wallet refused the connection.", "The wallet said: Not today"],
          const ConnectLexeIntent(),
        ),
        (
          const RejectedConnectState(),
          albyGo,
          ["The wallet refused the connection."],
          const ConnectNwcIntent(wallet: NwcWallet.albyGo),
        ),
        (
          const ExpiredConnectState(),
          const LexeConnectBy(),
          ["The request ran out before it was approved."],
          const ConnectLexeIntent(),
        ),
        (
          const FailedConnectState(
            error: ErrorView(kind: ErrorKind.network, message: "Offline"),
          ),
          albyGo,
          ["Offline"],
          const ConnectNwcIntent(wallet: NwcWallet.albyGo),
        ),
      ];
      for (final (state, by, lines, again) in cases) {
        final sent = await show(tester, credits(connect: flow(state, by)));
        for (final line in lines) {
          expect(find.text(line), findsOneWidget, reason: "$state");
        }
        expect(find.textContaining("The wallet said"), switch (lines.length) {
          2 => findsOneWidget,
          _ => findsNothing,
        });
        await tap(tester, "Try again");
        await tap(tester, "Close");
        expect(sent, [again, const DismissConnectIntent()], reason: "$state");
      }
    });

    testWidgets("asks again for a pasted string that failed, from the same "
        "wallet", (tester) async {
      const failed = FailedConnectState(
        error: ErrorView(kind: ErrorKind.other, message: "Not a connection"),
      );
      final pasted = credits(connect: flow(failed, const PastedConnectBy()));
      final sent = <Intent>[];
      var shown = credits();
      late StateSetter set;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: StatefulBuilder(
              builder: (context, setState) {
                set = setState;
                return ListView(
                  children: [
                    WalletCard(
                      credits: shown,
                      dispatch: (intent) {
                        sent.add(intent);
                        // The core's: the string fails, and a dismissed flow
                        // clears.
                        set(
                          () => shown = intent is PasteWalletIntent
                              ? pasted
                              : credits(),
                        );
                      },
                    ),
                  ],
                );
              },
            ),
          ),
        ),
      );
      await tap(tester, "Primal");
      await type(tester, "nostr+walletconnect://x");
      await tap(tester, "Connect");
      expect(find.text("Not a connection"), findsOneWidget);
      expect(find.byType(TextField), findsNothing);

      await tap(tester, "Try again");
      expect(sent.last, const DismissConnectIntent());
      expect(find.textContaining("In Primal, open Settings"), findsOneWidget);
      expect(
        tester.widget<TextField>(find.byType(TextField)).controller!.text,
        isEmpty,
      );

      // A card that didn't send the string can't tell its wallet.
      await show(tester, pasted);
      expect(find.text("Not a connection"), findsOneWidget);
      expect(find.text("Try again"), findsNothing);
      expect(find.text("Close"), findsOneWidget);
    });

    testWidgets("shows the connected wallet, and disconnects it", (
      tester,
    ) async {
      final ready = wallet(const ReadyWalletStanding(), expiresAt: dec4);
      var sent = await show(tester, credits(wallet: ready));
      expect(find.text("My Lexe wallet"), findsOneWidget);
      for (final line in walletLines(ready)) {
        expect(find.text(line), findsOneWidget);
      }
      expect(
        find.text(
          "This deletes lexe.bot's copy of the connection. Revoke it in your "
          "wallet too.",
        ),
        findsOneWidget,
      );
      expect(find.textContaining("The plan then ends"), findsNothing);
      // A wallet that can pay offers no other.
      expect(find.text("Connect again"), findsNothing);
      expect(find.text("Lexe"), findsNothing);
      await tap(tester, "Disconnect");
      expect(sent, const [DisconnectWalletIntent()]);

      // Beside "Disconnect", what it does to a plan the wallet renews.
      final renewing = credits(wallet: ready, renewsBy: RenewsBy.wallet);
      await show(tester, renewing);
      expect(find.text(disconnectNote(renewing)!), findsOneWidget);

      // One that can't pay says why, and offers to connect again.
      final revoked = wallet(const RevokedWalletStanding(why: "Revoked"));
      sent = await show(tester, credits(wallet: revoked));
      for (final line in walletLines(revoked)) {
        expect(find.text(line), findsOneWidget);
      }
      expect(find.text("Connect again"), findsOneWidget);
      expect(find.text(lead), findsNothing);
      await tap(tester, "Lexe");
      expect(sent, const [ConnectLexeIntent()]);
    });
  });

  group("the wallet card on the fake", () {
    /// The fake in `scenario`, once it has read the credit, started outside
    /// the test's fake clock, which would hold its replies.
    Future<ClientStore> start(WidgetTester tester, String scenario) async {
      final started = await tester.runAsync(() async {
        final store = startFake(scenario);
        await until(() => store.credits.value != null);
        return store;
      });
      return started!;
    }

    Future<void> show(WidgetTester tester, ClientStore store) =>
        tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: Scaffold(
              body: ListView(
                children: [
                  WalletCard(
                    credits: store.credits.value!,
                    dispatch: store.dispatch,
                  ),
                ],
              ),
            ),
          ),
        );

    /// Starts a flow by Lexe, and waits until its state `done` holds.
    Future<void> connect(
      WidgetTester tester,
      ClientStore store,
      bool Function(ConnectState? state) done,
    ) async {
      store.dispatch(const ConnectLexeIntent());
      await tester.runAsync(
        () => until(() => done(store.credits.value!.connect?.state)),
      );
      await show(tester, store);
    }

    testWidgets("shows no trace of wallets where they are off", (tester) async {
      // Tall enough to build the whole page.
      tester.view.physicalSize =
          const Size(800, 4000) * tester.view.devicePixelRatio;
      addTearDown(tester.view.resetPhysicalSize);
      final store = await start(tester, "no_credit");
      final off = store.credits.value!;
      expect(off.can.connectWallet, isFalse);
      final t = TestStore()
        ..signIn()
        ..apply(CreditsUpdate(credits: off));
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: CreditsPage(store: t.store),
        ),
      );
      expect(find.text("BITCOIN WALLET"), findsNothing);
      expect(find.byType(WalletCard), findsNothing);

      final on = (await start(tester, "signed_in")).credits.value!;
      t.apply(CreditsUpdate(credits: on));
      await tester.pump();
      expect(find.text("BITCOIN WALLET"), findsOneWidget);
    });

    testWidgets("connects a Lexe wallet once it is approved", (tester) async {
      final store = await start(tester, "signed_in");
      await connect(tester, store, (state) => state is OpenConnectState);
      expect(find.byType(QrCode), findsOneWidget);
      expect(find.text("Open in Lexe"), findsOneWidget);

      await tester.runAsync(
        () => until(() => store.credits.value!.wallet != null),
      );
      await show(tester, store);
      final wallet = store.credits.value!.wallet!;
      expect(find.text(wallet.name), findsOneWidget);
      // Named "Lexe", it doesn't say so twice.
      expect(walletLines(wallet).first, startsWith("Connected "));
      expect(find.text(walletLines(wallet).first), findsOneWidget);
      expect(find.text("Disconnect"), findsOneWidget);
    });

    testWidgets("says a wallet refused, or nobody approved", (tester) async {
      final refused = await start(tester, "connect_rejected");
      await connect(tester, refused, (state) => state is RejectedConnectState);
      expect(find.text("The wallet refused the connection."), findsOneWidget);
      expect(find.textContaining("The wallet said: "), findsOneWidget);
      expect(find.text("Try again"), findsOneWidget);

      final expires = await start(tester, "connect_expires");
      await connect(tester, expires, (state) => state is ExpiredConnectState);
      expect(
        find.text("The request ran out before it was approved."),
        findsOneWidget,
      );
    });

    testWidgets("says how a connected wallet stands", (tester) async {
      final cases = {
        "wallet_connected": (ReadyWalletStanding, false),
        "wallet_retrying": (RetryingWalletStanding, false),
        "wallet_revoked": (RevokedWalletStanding, true),
        "wallet_expired": (ExpiredWalletStanding, true),
      };
      for (final MapEntry(key: scenario, value: (standing, again))
          in cases.entries) {
        final store = await start(tester, scenario);
        await show(tester, store);
        final wallet = store.credits.value!.wallet!;
        expect(wallet.standing.runtimeType, standing, reason: scenario);
        for (final line in walletLines(wallet)) {
          expect(find.text(line), findsOneWidget, reason: scenario);
        }
        expect(
          find.text("Connect again"),
          again ? findsOneWidget : findsNothing,
          reason: scenario,
        );
      }
    });

    testWidgets("says a plan the wallet failed to renew ends at once", (
      tester,
    ) async {
      final store = await start(tester, "wallet_retrying");
      await show(tester, store);
      expect(
        find.text("The plan then ends at once unless you pay another way."),
        findsOneWidget,
      );
    });
  });
}
