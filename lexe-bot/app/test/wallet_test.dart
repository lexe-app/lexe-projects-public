// Connecting a wallet, and the wallets connected: the ways to connect one,
// the flow that connects one, as the choosers show them, and each wallet's
// row in the payment methods, from hand-made views and from the fake's.

import 'dart:math' show max;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        CompletingConnectState,
        ConnectBy,
        ConnectState,
        ConnectView,
        ConnectWalletIntent,
        ConnectedConnectState,
        CreditsUpdate,
        CreditsView,
        DismissConnectIntent,
        ErrorKind,
        ErrorView,
        ExpiredConnectState,
        ExpiredWalletStanding,
        FailedConnectState,
        LexeConnectBy,
        LexeConnectHow,
        NwcConnectBy,
        NwcConnectHow,
        NwcWallet,
        OfferView,
        OpenConnectState,
        PastedConnectBy,
        PastedConnectHow,
        ReadyWalletStanding,
        RejectedConnectState,
        RemoveWalletCreditsChange,
        RemoveWalletIntent,
        RetryingWalletStanding,
        RevokedWalletStanding,
        StartingConnectState,
        WalletKind,
        WalletPayWith,
        WalletView,
        WhyOut;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/credits.dart'
    show
        EndedFlow,
        FlowPanel,
        disconnectConfirm,
        flowPanel,
        methodsOf,
        walletLines,
        walletSummary;
import 'package:lexe_bot/places.dart' show Place, placesOf;
import 'package:lexe_bot/route/credits.dart' show CreditsPage;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show LxIcons, LxTheme;
import 'package:lexe_bot/widget/qr.dart' show QrCode;
import 'package:lexe_bot/widget/wallet_connect.dart' show WalletConnect;
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart'
    show UrlLauncherPlatform;

import 'credit_views.dart'
    show activePlan, creditsView, offerView, visa, walletView;
import 'fake.dart' show startFake, until;
import 'fixtures.dart' show RecordingLauncher, TestStore;

/// What the options lead with, in a chooser.
const lead = "Connect a Lightning wallet to let lexe.bot charge the wallet.";

/// What a wallet's options say where Lexe's connects read only.
const readOnlyHint =
    "A Lexe wallet connects read only here, so staging can't charge it.";

/// Each NWC wallet that makes a string to paste, and how, as lexe-router's
/// picker says.
const pasteHints = {
  "Zeus":
      "In Zeus, open Tools → Nostr Wallet Connect service, create a "
      "connection and copy the connection string.",
  "Primal":
      "In Primal, open Settings → Wallet → Connected Apps, create a "
      "connection and copy the connection string.",
  "Other wallet":
      "Create a connection for lexe.bot in your wallet, and paste the "
      "connection string here.",
};

/// What approving a flow lets lexe.bot do, with a Lexe wallet it can
/// charge.
const lexeGrants = [
  "lexe.bot can charge your Lexe wallet for your plan and any credits "
      "you buy",
  "You won't have to approve each payment",
  "lexe.bot can't charge more than the monthly budget you approve, fees "
      "included",
  "Nothing is charged yet",
];

/// A connection string, as a wallet makes one.
const uri = "nostr+walletconnect://test-only";

/// `when`, in unix seconds.
int secs(DateTime when) => when.millisecondsSinceEpoch ~/ 1000;

/// The offer, where a Lexe wallet connects read only if `lexeReadOnly`.
OfferView offer({bool lexeReadOnly = false}) => OfferView(
  planPrice: offerView.planPrice,
  allowance: offerView.allowance,
  weekly: offerView.weekly,
  topUpMinCents: offerView.topUpMinCents,
  topUpMin: offerView.topUpMin,
  topUpDefaultCents: offerView.topUpDefaultCents,
  topUpDefault: offerView.topUpDefault,
  topUpMaxCents: offerView.topUpMaxCents,
  topUpMax: offerView.topUpMax,
  lexeReadOnly: lexeReadOnly,
  planFreeMonths: offerView.planFreeMonths,
  searchPrice: offerView.searchPrice,
);

/// The panel of a flow by `by` in `state`, as the choosers show it.
FlowPanel? panelOf(
  ConnectState state, {
  ConnectBy by = const LexeConnectBy(),
  bool lexeReadOnly = false,
}) => flowPanel(
  ConnectView(by: by, state: state),
  offer(lexeReadOnly: lexeReadOnly),
);

/// A Lexe flow waiting for approval, with `left` until it expires.
FlowPanel lexeOpen({
  Duration left = const Duration(minutes: 10),
  bool lexeReadOnly = false,
}) => panelOf(
  OpenConnectState(
    link: "https://connect.invalid/lexe/test",
    expiresAt: secs(DateTime.now().add(left)),
  ),
  lexeReadOnly: lexeReadOnly,
)!;

/// What a wallet's options send as they end a flow.
const dismissed = "dismissed";

/// Shows the wallets to connect, or `panel` in their place, and gives what
/// they send: each flow started, each string pasted with its wallet, and
/// [dismissed].
Future<List<Object>> showOptions(
  WidgetTester tester,
  FlowPanel? panel, {
  String? hint,
}) async {
  final sent = <Object>[];
  await tester.pumpWidget(
    MaterialApp(
      theme: LxTheme.light(),
      home: Scaffold(
        body: ListView(
          padding: const EdgeInsets.all(16),
          children: [
            WalletConnect(
              panel: panel,
              lead: lead,
              hint: hint,
              onConnect: sent.add,
              onPaste: (uri, wallet) => sent.add((uri, wallet)),
              onDismiss: () => sent.add(dismissed),
            ),
          ],
        ),
      ),
    ),
  );
  await tester.pump();
  return sent;
}

/// Taps `finder`, and draws what follows, such as a dialog.
Future<void> tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.tap(finder);
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

Future<void> tapText(WidgetTester tester, String label) =>
    tap(tester, find.text(label));

/// Types `text` into the field, and draws what follows.
Future<void> type(WidgetTester tester, String text) async {
  await tester.enterText(find.byType(TextField), text);
  await tester.pump();
}

/// What the field holds.
String typed(WidgetTester tester) =>
    tester.widget<TextField>(find.byType(TextField)).controller!.text;

/// Draws a page tall enough to build all of it.
void tall(WidgetTester tester) {
  tester.view.physicalSize =
      const Size(800, 3000) * tester.view.devicePixelRatio;
  addTearDown(tester.view.resetPhysicalSize);
}

Widget page(ClientStore store) => MaterialApp(
  theme: LxTheme.light(),
  home: CreditsPage(key: ObjectKey(store), store: store),
);

/// The credit page over `credits`, and what it sends from now.
Future<TestStore> openPage(WidgetTester tester, CreditsView credits) async {
  tall(tester);
  final t = TestStore()
    ..signIn()
    ..apply(CreditsUpdate(credits: credits));
  await tester.pumpWidget(page(t.store));
  t.dispatched.clear();
  return t;
}

/// The row of the payment method `name`, in the payment methods.
Finder row(String name) => find
    .ancestor(
      of: find.text(name).last,
      matching: find.byWidgetPredicate(
        (widget) => switch (widget) {
          Container(decoration: BoxDecoration(border: Border())) => true,
          _ => false,
        },
      ),
    )
    .first;

/// `label` in the row of the payment method `name`.
Finder inRow(String name, String label) =>
    find.descendant(of: row(name), matching: find.text(label));

void main() {
  late RecordingLauncher launcher;
  setUp(() {
    launcher = RecordingLauncher();
    UrlLauncherPlatform.instance = launcher;
  });

  group("the wallets to connect", () {
    testWidgets("are Lexe, then the NWC wallets as lexe-router's picker runs "
        "them", (tester) async {
      final semantics = tester.ensureSemantics();
      final sent = await showOptions(tester, null);
      expect(find.text(lead), findsOneWidget);

      // Each in the picker's order, without those that approve on their
      // page.
      final labels = tester
          .widgetList<Text>(
            find.descendant(
              of: find.byType(OutlinedButton),
              matching: find.byType(Text),
            ),
          )
          .map((text) => text.data)
          .toList();
      expect(labels, ["Lexe", "Alby Go", "Zeus", "Primal", "Other wallet"]);

      // Lexe and Alby Go approve a link.
      await tapText(tester, "Lexe");
      await tapText(tester, "Alby Go");
      expect(sent, const [
        LexeConnectHow(),
        NwcConnectHow(wallet: NwcWallet.albyGo),
      ]);
      expect(find.byType(TextField), findsNothing);

      // The others make a string to paste, each under lexe-router's hint,
      // and say which is open.
      for (final MapEntry(key: label, value: hint) in pasteHints.entries) {
        await tapText(tester, label);
        expect(find.text(hint), findsOneWidget, reason: label);
        expect(find.byType(TextField), findsOneWidget, reason: label);
        for (final other in pasteHints.keys) {
          expect(
            tester.getSemantics(find.text(other)),
            isSemantics(isExpanded: other == label),
            reason: "$other, with $label open",
          );
        }
      }
      expect(sent, hasLength(2));

      // The same wallet again, or one that approves a link, closes the
      // field.
      await tapText(tester, "Other wallet");
      expect(find.byType(TextField), findsNothing);
      await tapText(tester, "Zeus");
      await tapText(tester, "Lexe");
      expect(find.byType(TextField), findsNothing);
      semantics.dispose();
    });

    testWidgets("center their rows, with none alone in the last", (
      tester,
    ) async {
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);
      var most = 0;
      for (var width = 320.0; width <= 900.0; width += 20.0) {
        tester.view.physicalSize = Size(width, 1200);
        await showOptions(tester, null);
        final rows = <double, List<Rect>>{};
        for (final button in find.byType(OutlinedButton).evaluate()) {
          final rect = tester.getRect(find.byWidget(button.widget));
          rows.putIfAbsent(rect.top, () => []).add(rect);
        }
        final widths = [
          for (final row in rows.values) row.last.right - row.first.left,
        ];
        // Each row's middle is the options', which a lone row's is too.
        final options = tester.getRect(
          find
              .ancestor(of: find.text(lead), matching: find.byType(Column))
              .first,
        );
        for (final row in rows.values) {
          final middle = (row.first.left + row.last.right) / 2.0;
          expect(middle, closeTo(options.center.dx, 1.0), reason: "$width");
        }
        most = max(most, rows.length);
        if (rows.length != 2) continue;
        expect(rows.values.last.length, greaterThan(1), reason: "$width");
        // No nearer than by moving a button from one row to the other.
        final moved = rows.values.first.last.width;
        expect(
          (widths[0] - widths[1]).abs(),
          lessThanOrEqualTo(moved + 8.0),
          reason: "$width",
        );
      }
      expect(most, greaterThan(1));
    });

    testWidgets("send a pasted string, emptied from the field first, and "
        "keep it nowhere", (tester) async {
      final sent = <(String, NwcWallet)>[];
      String? left;
      await tester.pumpWidget(
        MaterialApp(
          theme: LxTheme.light(),
          home: Scaffold(
            body: ListView(
              children: [
                WalletConnect(
                  panel: null,
                  onConnect: (_) {},
                  onPaste: (uri, wallet) {
                    // What the field holds as the string is sent.
                    left = typed(tester);
                    sent.add((uri, wallet));
                  },
                  onDismiss: () {},
                ),
              ],
            ),
          ),
        ),
      );
      await tapText(tester, "Zeus");
      expect(
        find.text(
          "A connection string lets lexe.bot spend from the wallet. The "
          "string goes to lexe.bot and is not kept on this device.",
        ),
        findsOneWidget,
      );

      // Hidden as it is typed, and never suggested, corrected or filled in.
      final field = tester.widget<TextField>(find.byType(TextField));
      expect(field.obscureText, isTrue);
      expect(field.autocorrect, isFalse);
      expect(field.enableSuggestions, isFalse);
      expect(field.enableIMEPersonalizedLearning, isFalse);
      expect(field.autofillHints, isNull);

      // Nothing typed for one wallet carries to another, or past the
      // field's close.
      await type(tester, uri);
      await tapText(tester, "Primal");
      expect(typed(tester), isEmpty);
      await type(tester, uri);
      await tapText(tester, "Primal");
      expect(find.byType(TextField), findsNothing);
      await tapText(tester, "Primal");
      expect(typed(tester), isEmpty);

      await type(tester, uri);
      await tapText(tester, "Connect");
      expect(sent, const [(uri, NwcWallet.primal)]);
      expect(left, isEmpty);
      expect(find.byType(TextField), findsNothing);
    });

    testWidgets("connect from the plan's chooser, saying where Lexe's wallet "
        "connects read only", (tester) async {
      final t = await openPage(
        tester,
        creditsView(
          WhyOut.noPlan,
          balanceMicro: 0,
          connectWallet: true,
          offer: offer(lexeReadOnly: true),
        ),
      );
      await tapText(tester, "Start the plan");
      expect(find.text(lead), findsNothing);
      await tapText(tester, "Connect a wallet");
      expect(find.text(lead), findsOneWidget);
      expect(find.text(readOnlyHint), findsOneWidget);

      await tapText(tester, "Lexe");
      await tapText(tester, "Primal");
      await type(tester, uri);
      await tapText(tester, "Connect");
      expect(t.dispatched, const [
        ConnectWalletIntent(how: LexeConnectHow()),
        ConnectWalletIntent(
          how: PastedConnectHow(uri: uri, wallet: NwcWallet.primal),
        ),
      ]);
    });
  });

  group("a wallet's flow", () {
    testWidgets("shows as it starts, opens and finishes", (tester) async {
      await showOptions(tester, panelOf(const StartingConnectState()));
      expect(find.text("Starting…"), findsOneWidget);
      expect(find.text("Lexe"), findsNothing);

      final expiresAt = secs(DateTime.now().add(const Duration(minutes: 10)));
      const link = "https://connect.invalid/lexe/test";
      var sent = await showOptions(
        tester,
        panelOf(OpenConnectState(link: link, expiresAt: expiresAt)),
      );
      expect(find.byType(QrCode), findsOneWidget);
      expect(find.text("Scan with the Lexe app"), findsOneWidget);
      expect(find.textContaining("QR code expires in "), findsOneWidget);
      await tapText(tester, "Continue in Lexe");
      expect(launcher.opened, [link]);
      await tapText(tester, "Cancel");
      expect(sent, const [dismissed]);

      // A wallet's own app is "your wallet", as its link may open another.
      const albyGo = NwcConnectBy(wallet: NwcWallet.albyGo);
      const nwc = "nostr+walletauth://wallet.invalid?flow=1";
      await showOptions(
        tester,
        panelOf(
          OpenConnectState(link: nwc, expiresAt: expiresAt),
          by: albyGo,
        ),
      );
      expect(find.byType(QrCode), findsOneWidget);
      expect(find.text("Scan with Alby Go"), findsOneWidget);
      await tapText(tester, "Continue in your wallet");
      expect(launcher.opened, [link, nwc]);

      // A wallet's page, which a flow started elsewhere opened, has no QR
      // code: the browser goes there.
      const coinos = NwcConnectBy(wallet: NwcWallet.coinos);
      const onPage = "https://wallet.invalid/apps/new?flow=1";
      await showOptions(
        tester,
        panelOf(
          OpenConnectState(link: onPage, expiresAt: expiresAt),
          by: coinos,
        ),
      );
      expect(find.byType(QrCode), findsNothing);
      expect(
        find.text("Approve the connection on Coinos's page"),
        findsOneWidget,
      );
      expect(find.textContaining("This request expires in "), findsOneWidget);
      expect(find.textContaining("Scan with"), findsNothing);
      await tapText(tester, "Continue in Coinos");
      expect(launcher.opened, [link, nwc, onPage]);

      // One that may go to another host is neither shown nor opened.
      await showOptions(
        tester,
        panelOf(
          OpenConnectState(
            link: "https://coin.example@evil.example/x",
            expiresAt: expiresAt,
          ),
          by: coinos,
        ),
      );
      expect(find.byType(QrCode), findsNothing);
      expect(
        find.text(
          "This connection's link isn't a plain web address, so this app "
          "doesn't open the link.",
        ),
        findsOneWidget,
      );
      expect(find.byType(FilledButton), findsNothing);
      expect(find.text("Cancel"), findsOneWidget);

      sent = await showOptions(tester, panelOf(const CompletingConnectState()));
      expect(find.text("Finishing the connection…"), findsOneWidget);
      expect(sent, isEmpty);
    });

    testWidgets("says what approving lets lexe.bot do, under its code", (
      tester,
    ) async {
      await showOptions(tester, lexeOpen());
      double top(Finder finder) => tester.getTopLeft(finder).dy;
      final tops = [
        top(find.text("Scan with the Lexe app")),
        top(find.textContaining("QR code expires in")),
        top(find.byType(QrCode)),
        top(find.text("Continue in Lexe")),
        top(find.text("Once you approve…")),
        for (final line in lexeGrants) top(find.text(line)),
        top(find.text("Cancel")),
      ];
      expect(tops, [...tops]..sort());

      // Centered, as a code to scan, but for what approving does.
      final middle = tester.getCenter(find.byType(QrCode)).dx;
      for (final finder in [
        find.text("Scan with the Lexe app"),
        find.widgetWithText(FilledButton, "Continue in Lexe"),
      ]) {
        expect(tester.getCenter(finder).dx, closeTo(middle, 0.5));
      }
      expect(
        tester.getTopLeft(find.text("Once you approve…")).dx,
        lessThan(tester.getTopLeft(find.byType(QrCode)).dx),
      );
      // Each with a check mark, which a screen reader leaves out.
      expect(find.byIcon(LxIcons.check), findsNWidgets(lexeGrants.length));
      final semantics = tester.ensureSemantics();
      expect(
        tester.getSemantics(find.text(lexeGrants.first)).label,
        contains(["Once you approve…", ...lexeGrants].join("\n")),
      );
      semantics.dispose();

      // On staging, a Lexe wallet connects read only.
      await showOptions(tester, lexeOpen(lexeReadOnly: true));
      for (final line in [
        "lexe.bot can see your Lexe wallet and the wallet's balance",
        "lexe.bot can't charge the wallet on staging",
      ]) {
        expect(find.text(line), findsOneWidget);
      }
      expect(find.text(lexeGrants.first), findsNothing);
    });

    testWidgets("counts down to its end, which a screen reader isn't told of "
        "as it ticks", (tester) async {
      final semantics = tester.ensureSemantics();
      final countdown = find.textContaining("QR code expires in");
      const time = r" \(at \d{1,2}:\d\d\s[AP]M\)$";
      Future<String> at(Duration left) async {
        await showOptions(tester, lexeOpen(left: left));
        return tester.widget<Text>(countdown).data!;
      }

      expect(
        await at(const Duration(minutes: 9, seconds: 20)),
        matches("^QR code expires in 9 minutes$time"),
      );
      expect(
        await at(const Duration(minutes: 1, seconds: 15)),
        matches("^QR code expires in 1 minute$time"),
      );
      expect(
        await at(const Duration(seconds: 30)),
        matches("^QR code expires in less than a minute$time"),
      );

      // The flow says itself as it changes, but its countdown apart.
      final flow = tester.getSemantics(find.text("Scan with the Lexe app"));
      expect(flow.getSemanticsData().flagsCollection.isLiveRegion, isTrue);
      expect(flow.label, isNot(contains("expires")));
      final line = tester.getSemantics(countdown);
      expect(line.getSemanticsData().flagsCollection.isLiveRegion, isFalse);
      expect(line.label, startsWith("QR code expires in"));
      semantics.dispose();
    });

    testWidgets("says how it ended, and starts again", (tester) async {
      const albyGo = NwcConnectBy(wallet: NwcWallet.albyGo);
      const byAlbyGo = NwcConnectHow(wallet: NwcWallet.albyGo);
      const offline = ErrorView(kind: ErrorKind.network, message: "Offline");
      final cases = <(ConnectState, ConnectBy, String, Object)>[
        (
          const RejectedConnectState(why: "Not today"),
          const LexeConnectBy(),
          "Not today",
          const LexeConnectHow(),
        ),
        (
          const RejectedConnectState(),
          albyGo,
          "Couldn't connect the wallet.",
          byAlbyGo,
        ),
        (
          const ExpiredConnectState(),
          const LexeConnectBy(),
          "The request timed out before it was approved.",
          const LexeConnectHow(),
        ),
        (const FailedConnectState(error: offline), albyGo, "Offline", byAlbyGo),
      ];
      for (final (state, by, line, again) in cases) {
        final sent = await showOptions(tester, panelOf(state, by: by));
        expect(find.text(line), findsOneWidget, reason: "$state");
        await tapText(tester, "Try again");
        await tapText(tester, "Close");
        expect(sent, [again, dismissed], reason: "$state");
      }

      // A wallet the core doesn't name can't be tried again from here.
      await showOptions(
        tester,
        panelOf(const ExpiredConnectState(), by: const NwcConnectBy()),
      );
      expect(find.text("Try again"), findsNothing);
      expect(find.text("Close"), findsOneWidget);
    });

    testWidgets("asks again for a pasted string that failed, from the same "
        "wallet", (tester) async {
      const notOne = ErrorView(
        kind: ErrorKind.other,
        message: "Not a connection",
      );
      final failed = panelOf(
        const FailedConnectState(error: notOne),
        by: const PastedConnectBy(),
      );

      /// The options, anew under `key`, which show `failed` once a string is
      /// sent, or from the start if `sent`, and the wallets once dismissed,
      /// as the core's do.
      Future<void> show(Key key, {bool sent = false}) {
        var panel = sent ? failed : null;
        return tester.pumpWidget(
          MaterialApp(
            theme: LxTheme.light(),
            home: Scaffold(
              body: StatefulBuilder(
                key: key,
                builder: (context, setState) => ListView(
                  children: [
                    WalletConnect(
                      panel: panel,
                      onConnect: (_) {},
                      onPaste: (_, _) => setState(() => panel = failed),
                      onDismiss: () => setState(() => panel = null),
                    ),
                  ],
                ),
              ),
            ),
          ),
        );
      }

      await show(const ValueKey("sent"));
      await tapText(tester, "Primal");
      await type(tester, uri);
      await tapText(tester, "Connect");
      expect(find.text("Not a connection"), findsOneWidget);
      expect(find.byType(TextField), findsNothing);
      await tapText(tester, "Try again");
      expect(find.text(pasteHints["Primal"]!), findsOneWidget);
      expect(typed(tester), isEmpty);

      // Options that didn't send the string can't tell its wallet, so any
      // wallet's.
      await show(const ValueKey("found"), sent: true);
      await tapText(tester, "Try again");
      expect(find.text(pasteHints["Other wallet"]!), findsOneWidget);
    });

    testWidgets("ends once connected from the plan's chooser, which then "
        "picks the wallet", (tester) async {
      CreditsView credits({
        ConnectState? state,
        int? connected,
        List<WalletView> wallets = const [],
      }) => creditsView(
        WhyOut.noPlan,
        balanceMicro: 0,
        connectWallet: true,
        wallets: wallets,
        connect: state == null
            ? null
            : ConnectView(
                by: const LexeConnectBy(),
                state: state,
                wallet: connected,
              ),
      );
      final t = await openPage(tester, credits());
      await tapText(tester, "Start the plan");
      await tapText(tester, "Connect a wallet");
      await tapText(tester, "Lexe");
      final open = OpenConnectState(
        link: "https://connect.invalid/lexe/test",
        expiresAt: secs(DateTime.now().add(const Duration(minutes: 10))),
      );
      t.apply(CreditsUpdate(credits: credits(state: open)));
      await tester.pump();
      expect(find.byType(QrCode), findsOneWidget);

      t.dispatched.clear();
      final lexe = walletView(7, kind: WalletKind.lexe, name: "Lexe");
      t.apply(
        CreditsUpdate(
          credits: credits(
            state: const ConnectedConnectState(),
            connected: 7,
            wallets: [lexe],
          ),
        ),
      );
      await tester.pump();
      expect(t.dispatched, const [DismissConnectIntent()]);
      expect(find.byType(QrCode), findsNothing);
      expect(
        find.widgetWithText(FilledButton, r"Pay $25 with Lexe"),
        findsOneWidget,
      );
    });
  });

  group("a wallet's row in the payment methods", () {
    final until = secs(DateTime.now().add(const Duration(days: 18)));

    testWidgets("says what it is and how it stands, and connects one that "
        "can't pay again", (tester) async {
      final wallets = [
        walletView(
          1,
          expiresAt: secs(DateTime.now().add(const Duration(days: 120))),
        ),
        walletView(
          2,
          name: "Zeus",
          standing: const RevokedWalletStanding(why: "Revoked in the wallet"),
          pays: false,
        ),
        walletView(
          3,
          kind: WalletKind.lexe,
          name: "Lexe",
          standing: const ExpiredWalletStanding(),
          expiresAt: secs(DateTime.now().subtract(const Duration(days: 2))),
          pays: false,
        ),
        walletView(
          4,
          name: "Alby Go",
          standing: RetryingWalletStanding(
            why: "Too little to pay",
            at: secs(DateTime.now().add(const Duration(hours: 5))),
          ),
        ),
      ];
      CreditsView credits({bool connectWallet = true}) => creditsView(
        null,
        plan: activePlan(until),
        card: visa,
        wallets: wallets,
        planWith: const WalletPayWith(id: 1),
        connectWallet: connectWallet,
        addCard: false,
      );
      final t = await openPage(tester, credits());
      for (final wallet in wallets) {
        expect(row(wallet.name), findsOneWidget, reason: wallet.name);
        // Its summary breaks only between its halves.
        final summary = walletSummary(
          wallet,
        ).split(" · ").map((half) => half.replaceAll(" ", " ")).join(" · ");
        expect(inRow(wallet.name, summary), findsOneWidget);
        for (final line in walletLines(wallet)) {
          expect(inRow(wallet.name, line), findsOneWidget, reason: line);
        }
      }
      // Only one whose connection can't pay connects again: not one whose
      // charge failed, which is tried again.
      expect(find.text("Connect again"), findsNWidgets(2));
      expect(inRow("Lexe", "Connect again"), findsOneWidget);
      expect(inRow("Zeus", "Connect again"), findsOneWidget);

      // Lexe's approves a link, in its row.
      await tap(tester, inRow("Lexe", "Connect again"));
      expect(t.dispatched, const [
        ConnectWalletIntent(how: LexeConnectHow(), replaces: 3),
      ]);

      // A wallet that makes a string asks for one, in its row, until
      // closed.
      t.dispatched.clear();
      await tap(tester, inRow("Zeus", "Connect again"));
      await tap(tester, find.widgetWithText(OutlinedButton, "Zeus"));
      await type(tester, uri);
      await tapText(tester, "Connect");
      expect(t.dispatched, const [
        ConnectWalletIntent(
          how: PastedConnectHow(uri: uri, wallet: NwcWallet.zeus),
          replaces: 2,
        ),
      ]);
      await tapText(tester, "Cancel");
      expect(find.widgetWithText(OutlinedButton, "Zeus"), findsNothing);
      expect(inRow("Zeus", "Connect again"), findsOneWidget);

      // Where wallets are off, they only disconnect.
      t.apply(CreditsUpdate(credits: credits(connectWallet: false)));
      await tester.pump();
      expect(find.text("Connect again"), findsNothing);
      expect(find.text("Disconnect"), findsNWidgets(wallets.length));
    });

    testWidgets("disconnects it once confirmed, saying if the plan then "
        "ends", (tester) async {
      CreditsView credits({RemoveWalletCreditsChange? changing}) => creditsView(
        null,
        plan: activePlan(until),
        wallets: [
          walletView(1),
          walletView(2, name: "Coinos"),
        ],
        planWith: const WalletPayWith(id: 1),
        connectWallet: true,
        addCard: false,
        changing: changing,
      );
      final t = await openPage(tester, credits());
      final asks = {
        for (final method in methodsOf(credits()))
          method.name: disconnectConfirm(credits(), method),
      };
      expect(
        asks["Alby Hub"]!.body,
        startsWith(
          "The plan renews with Alby Hub, so disconnecting ends the "
          "plan on ",
        ),
      );
      expect(asks["Coinos"]!.body, "Revoke the connection in your wallet too.");

      for (final MapEntry(key: name, value: (:title, :body)) in asks.entries) {
        await tap(tester, inRow(name, "Disconnect"));
        expect(find.text(title), findsOneWidget, reason: name);
        expect(find.text(body), findsOneWidget, reason: name);
        await tapText(tester, "Cancel");
      }
      expect(t.dispatched, isEmpty);

      await tap(tester, inRow("Alby Hub", "Disconnect"));
      await tap(tester, find.widgetWithText(FilledButton, "Disconnect"));
      expect(t.dispatched, const [RemoveWalletIntent(id: 1)]);

      // Its button waits while the core disconnects it.
      t.apply(
        CreditsUpdate(
          credits: credits(changing: const RemoveWalletCreditsChange(id: 1)),
        ),
      );
      await tester.pump();
      TextButton button(String name) => tester.widget(
        find.descendant(of: row(name), matching: find.byType(TextButton)),
      );
      expect(button("Alby Hub").onPressed, isNull);
      expect(button("Coinos").onPressed, isNotNull);
    });
  });

  group("on the fake", () {
    /// The fake in `scenario`, once it has read the credit, started outside
    /// the test's fake clock, which would hold its replies, and its page.
    Future<ClientStore> open(WidgetTester tester, String scenario) async {
      tall(tester);
      final store = (await tester.runAsync(() async {
        final store = startFake(scenario);
        await until(() => store.credits.value != null);
        return store;
      }))!;
      await tester.pumpWidget(page(store));
      await tester.pump();
      return store;
    }

    /// Waits until `done` holds of the credit, and draws it.
    Future<void> follow(
      WidgetTester tester,
      ClientStore store,
      bool Function(CreditsView credits) done,
    ) async {
      await tester.runAsync(() => until(() => done(store.credits.value!)));
      await tester.pump();
    }

    testWidgets("offers no wallet where wallets are off", (tester) async {
      final off = await open(tester, "no_credit");
      expect(off.credits.value!.can.connectWallet, isFalse);
      placesOf(off)
        ..openChooser(Place.plan)
        ..openChooser(Place.add);
      await tester.pump();
      expect(find.text("Connect a wallet"), findsNothing);

      final on = await open(tester, "signed_in");
      placesOf(on).openChooser(Place.add);
      await tester.pump();
      expect(find.text("Connect a wallet"), findsOneWidget);
    });

    testWidgets("connects a Lexe wallet once it is approved, which pays for "
        "the plan", (tester) async {
      final store = await open(tester, "plan_none");
      await tapText(tester, "Start plan");
      await tapText(tester, "Connect a wallet");
      await tapText(tester, "Lexe");
      await follow(
        tester,
        store,
        (credits) => credits.connect?.state is OpenConnectState,
      );
      expect(find.byType(QrCode), findsOneWidget);
      expect(find.text("Continue in Lexe"), findsOneWidget);

      await follow(
        tester,
        store,
        (credits) =>
            credits.methods.wallets.isNotEmpty && credits.connect == null,
      );
      final wallet = store.credits.value!.methods.wallets.single;
      await tapText(tester, "Payment methods");
      expect(row(wallet.name), findsOneWidget);
      // Named "Lexe", its row says only when it connected, once, as the
      // row joins its words.
      final summary = walletSummary(wallet);
      expect(summary, startsWith("Connected "));
      expect(inRow(wallet.name, summary.replaceAll(" ", "\u00a0")), findsOne);
      final connected = find.descendant(
        of: row(wallet.name),
        matching: find.textContaining("Connected"),
      );
      expect(connected, findsOne);
      expect(
        find.descendant(
          of: find.byType(FilledButton),
          matching: find.textContaining(
            RegExp("^Pay .* with ${RegExp.escape(wallet.name)}\$"),
          ),
        ),
        findsOneWidget,
      );
    });

    testWidgets("says a wallet refused, or nobody approved", (tester) async {
      final cases = {
        "connect_rejected": (ConnectState? state) =>
            state is RejectedConnectState,
        "connect_expires": (ConnectState? state) =>
            state is ExpiredConnectState,
      };
      for (final MapEntry(key: scenario, value: ended) in cases.entries) {
        final store = await open(tester, scenario);
        placesOf(store).connectWallet(Place.add, const LexeConnectHow());
        await follow(tester, store, (credits) => ended(credits.connect?.state));
        final credits = store.credits.value!;
        final panel = flowPanel(credits.connect!, credits.offer);
        for (final line in (panel! as EndedFlow).lines) {
          expect(find.text(line), findsOneWidget, reason: scenario);
        }
        expect(find.text("Try again"), findsOneWidget, reason: scenario);
      }
    });

    testWidgets("says how a connected wallet stands, and connects one again "
        "whose connection can't pay", (tester) async {
      // How "Connect again" connects it: none for one that can pay; a Lexe
      // wallet by a new flow; an Alby Hub, which the app doesn't offer, by a
      // string pasted again, from the wallets to pick from.
      final cases = {
        "wallet_connected": (ReadyWalletStanding, null),
        "wallet_retrying": (RetryingWalletStanding, null),
        "wallet_revoked": (RevokedWalletStanding, LexeConnectBy),
        "wallet_expired": (ExpiredWalletStanding, PastedConnectBy),
      };
      for (final MapEntry(key: scenario, value: (standing, by))
          in cases.entries) {
        final store = await open(tester, scenario);
        await tapText(tester, "Payment methods");
        final wallet = store.credits.value!.methods.wallets.first;
        expect(wallet.standing.runtimeType, standing, reason: scenario);
        for (final line in walletLines(wallet)) {
          expect(inRow(wallet.name, line), findsOneWidget, reason: line);
        }
        final again = inRow(wallet.name, "Connect again");
        expect(again, by == null ? findsNothing : findsOne, reason: scenario);
        if (by == null) continue;

        await tap(tester, again);
        if (by == PastedConnectBy) {
          await tap(
            tester,
            find.widgetWithText(OutlinedButton, "Other wallet"),
          );
          await type(tester, uri);
          await tapText(tester, "Connect");
        }
        await follow(tester, store, (credits) => credits.connect != null);
        final connect = store.credits.value!.connect!;
        expect(connect.by.runtimeType, by, reason: scenario);
        expect(connect.replaces, wallet.id, reason: scenario);
      }
    });

    testWidgets("disconnects a wallet the plan renews with, saying the plan "
        "then ends", (tester) async {
      final store = await open(tester, "wallet_retrying");
      final credits = store.credits.value!;
      final wallet = credits.methods.wallets.first;
      final method = methodsOf(
        credits,
      ).firstWhere((method) => method.wallet?.id == wallet.id);
      final (:title, :body) = disconnectConfirm(credits, method);
      expect(body, contains("so disconnecting ends the plan "));

      await tapText(tester, "Payment methods");
      await tap(tester, inRow(wallet.name, "Disconnect"));
      expect(find.text(title), findsOneWidget);
      expect(find.text(body), findsOneWidget);
      await tap(tester, find.widgetWithText(FilledButton, "Disconnect"));
      await follow(
        tester,
        store,
        (credits) => credits.methods.wallets.every((w) => w.id != wallet.id),
      );
      expect(find.text(title), findsNothing);
      expect(find.text(walletLines(wallet).first), findsNothing);
    });
  });
}
