// "Verification": the page per state of this device's checks of the hosts,
// and of the cloud home's report of its checkers, from hand-made settings.

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AdvisoriesTcbView,
        ApprovalMode,
        CheckingDepositView,
        CheckingEnclaveCheckView,
        DirectEnclaveCheckView,
        EnclaveCheckView,
        EnclaveReportView,
        EnclavesView,
        FailedCheckView,
        FailedEnclaveCheckView,
        HostCheckView,
        MeasurementView,
        PassedCheckView,
        ProofView,
        ReleaseLogView,
        ReleaseView,
        SettingsUpdate,
        SettingsView,
        TcbView,
        UnknownEnclaveCheckView,
        UpToDateTcbView,
        VerificationView,
        VerifiedEnclaveCheckView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lexe_bot/appearance.dart' show Appearance, AppearanceScope;
import 'package:lexe_bot/route/verification.dart'
    show
        VerificationPage,
        cloudHomeUnchecked,
        computer,
        keyHostUnchecked,
        models,
        unreported,
        verificationLinks;
import 'package:lexe_bot/style.dart' show LxTheme;

import 'fixtures.dart' show TestStore, aboutNothing, sendAsk, unverified;

final now = DateTime(2026, 12, 8, 12);
final at = DateTime(2026, 12, 8, 9, 14).millisecondsSinceEpoch;
final later = DateTime(2026, 12, 8, 10, 30).millisecondsSinceEpoch;
const checked = "Checked by this device on Dec 8, 9:14\u202fAM.";

const azure = [
  "Intel signed the host's hardware report, and Microsoft signed the host's "
      "virtual TPM, so the host is a confidential VM.",
  "The connection's key is part of the hardware report, so the connection ends "
      "inside that VM.",
  "The host runs lexe.cloud release 0.4.2 of 2026-12-01, built from public "
      "source at 4f1c2a9e7b3d.",
  "That release is in lexe.cloud's public release log, and lexe.cloud sent no "
      "revocation of that release.",
  "The host's measurements match that release.",
  "Intel lists the host's firmware as up to date.",
];

const release = ReleaseView(
  date: "2026-12-01",
  revision: "4f1c2a9e7b3d",
  image: "5a5a",
  link: "https://lexe.cloud.test/releases/0.4.2",
);

const roleLine =
    "The host's virtual TPM records that the host is a key host and has run no "
    "cloud home since it started, and the hardware report covers that record.";

const reservedLine =
    "This check proved the VM had reserved the desktop for this account. "
    "The proof covered only that boot.";
const unprovenLine =
    "This desktop check passed without proof of a reservation for this "
    "account.";

/// What an Azure host running a logged release proved.
ProofView proof({
  bool vtpm = true,
  bool keyHostRole = false,
  bool? desktopWake,
  ReleaseView? release = release,
  TcbView tcb = const UpToDateTcbView(),
}) => ProofView(
  vtpm: vtpm,
  keyHostRole: keyHostRole,
  desktopWake: desktopWake,
  version: "0.4.2",
  release: release,
  tcb: tcb,
  measurements: const [
    MeasurementView(name: "PCR 4", value: "4c4c"),
    MeasurementView(name: "PCR 11", value: "b1b1"),
  ],
);

HostCheckView passed([ProofView? p]) => HostCheckView(
  passed: PassedCheckView(at: at, proof: p),
);

/// The cloud home's report that its models' checker verified Tinfoil's
/// router enclave, or `check`, and web search's `search`.
EnclavesView enclaves({EnclaveCheckView? check, EnclaveCheckView? search}) =>
    EnclavesView(
      at: at,
      models: check ?? VerifiedEnclaveCheckView(report: report()),
      search: search,
    );

/// What a checker verified of Tinfoil's router enclave.
EnclaveReportView report({
  String host = "router-0.tinfoil.sh",
  String? release = "v0.0.183",
  String? releaseLink = "https://github.com/$repo/releases/tag/v0.0.183",
  String? proxy = "tinfoil-proxy 0.2.3",
}) => EnclaveReportView(
  host: host,
  repo: repo,
  release: release,
  releaseLink: releaseLink,
  verifiedAt: DateTime(2026, 12, 8, 9, 2).millisecondsSinceEpoch,
  proxy: proxy,
  measurements: const [
    MeasurementView(name: "Release digest", value: "9393"),
    MeasurementView(name: "HPKE key", value: "d0d0"),
  ],
);

const repo = "tinfoilsh/confidential-model-router";

const reported = "Reported by Cloud on Dec 8, 9:14\u202fAM.";

const verified = [
  "Cloud's checker (tinfoil-proxy 0.2.3) verified Tinfoil's enclave at "
      "router-0.tinfoil.sh, on Dec 8, 9:02\u202fAM.",
  "The enclave runs Tinfoil's published code: $repo, release v0.0.183.",
  "Requests are encrypted to that enclave's key.",
];

const modelsFailed =
    "Cloud has no report from its checker. Nothing goes to a model unchecked, "
    "so if the checker has failed, the agent can't answer until the checker "
    "recovers.";

VerificationView verification({
  HostCheckView cloudHome = const HostCheckView(),
  HostCheckView keyHost = const HostCheckView(),
  EnclavesView? enclaves,
  ReleaseLogView? log,
  bool computer = false,
}) => VerificationView(
  cloudHome: cloudHome,
  keyHost: keyHost,
  enclaves: enclaves,
  enclavesSince: "0.0.53",
  log: log,
  computer: computer,
  verifyUrl: unverified.verifyUrl,
  logUrl: unverified.logUrl,
);

void main() {
  /// The page over `view`, tall enough to show it all.
  Future<void> open(WidgetTester tester, VerificationView view) async {
    tester.view.physicalSize =
        const Size(800, 4000) * tester.view.devicePixelRatio;
    addTearDown(tester.view.resetPhysicalSize);
    final t = TestStore()..signIn();
    t.apply(
      SettingsUpdate(
        settings: SettingsView(
          modelFixed: false,
          mode: ApprovalMode.ask,
          send: sendAsk,
          memory: true,
          about: aboutNothing,
          deposit: const CheckingDepositView(),
          earlierDeposits: const [],
          verification: view,
          version: "lexe.bot 0.1.2",
        ),
      ),
    );
    await tester.pumpWidget(
      AppearanceScope(
        appearance: Appearance(ThemeMode.system),
        child: MaterialApp(
          theme: LxTheme.light(),
          home: VerificationPage(store: t.store, now: now),
        ),
      ),
    );
    await tester.pump();
  }

  Finder text(String text) => find.text(text);

  testWidgets("says what each check does before any ran", (tester) async {
    await open(tester, verification());
    expect(text(cloudHomeUnchecked), findsOneWidget);
    expect(text(keyHostUnchecked), findsOneWidget);
    expect(text(azure[0]), findsNothing);
    expect(text("A COMPUTER OF YOURS"), findsNothing);
    expect(text("What this app trusts"), findsNothing);
  });

  testWidgets("shows what a good check proved, its measurements closed", (
    tester,
  ) async {
    await open(tester, verification(cloudHome: passed(proof())));
    expect(text(checked), findsOneWidget);
    for (final line in azure) {
      expect(text(line), findsOneWidget);
    }
    expect(text(keyHostUnchecked), findsOneWidget);
    expect(text("4c4c"), findsNothing);
    await tester.tap(text("Measurements"));
    await tester.pumpAndSettle();
    expect(text("PCR 4"), findsOneWidget);
    expect(find.widgetWithText(SelectableText, "4c4c"), findsOneWidget);
  });

  testWidgets("drops the TPM where the platform has none", (tester) async {
    await open(tester, verification(keyHost: passed(proof(vtpm: false))));
    expect(text(cloudHomeUnchecked), findsOneWidget);
    expect(
      text(
        "Intel signed the host's hardware report, so the host is a "
        "confidential VM.",
      ),
      findsOneWidget,
    );
  });

  testWidgets("says the key host's role after the connection, if recorded", (
    tester,
  ) async {
    await open(tester, verification(keyHost: passed(proof(keyHostRole: true))));
    expect(text(roleLine), findsOneWidget);
    final role = tester.getTopLeft(text(roleLine)).dy;
    expect(role, greaterThan(tester.getTopLeft(text(azure[1])).dy));
    expect(role, lessThan(tester.getTopLeft(text(azure[2])).dy));

    await open(tester, verification(keyHost: passed(proof())));
    expect(text(azure[1]), findsOneWidget);
    expect(text(roleLine), findsNothing);
  });

  testWidgets("names the advisories Intel lists", (tester) async {
    const tcb = AdvisoriesTcbView(ids: ["INTEL-SA-00837", "INTEL-SA-01036"]);
    await open(tester, verification(keyHost: passed(proof(tcb: tcb))));
    expect(
      text(
        "Intel lists advisories for the host's firmware level, which "
        "lexe.cloud accepts: INTEL-SA-00837 and INTEL-SA-01036.",
      ),
      findsOneWidget,
    );
  });

  testWidgets("distinguishes a legacy desktop check from no record", (
    tester,
  ) async {
    final legacy = passed(proof(desktopWake: false));
    await open(tester, verification(cloudHome: legacy));
    expect(text(unprovenLine), findsOneWidget);
    expect(text(reservedLine), findsNothing);

    await open(tester, verification(cloudHome: passed(proof())));
    expect(text(unprovenLine), findsNothing);
    expect(text(reservedLine), findsNothing);
  });

  testWidgets("shows a later failure above the verified desktop check", (
    tester,
  ) async {
    final failed = FailedCheckView(
      at: later,
      error: "The relay proved no release from the log",
    );
    final desktop = passed(proof(desktopWake: true));
    final check = HostCheckView(passed: desktop.passed, failed: failed);
    await open(tester, verification(cloudHome: check));
    const failure =
        "The last check, on Dec 8, 10:30\u202fAM, failed. Reason: The relay "
        "proved no release from the log. This device has given that host "
        "nothing since.";
    final above = tester.getTopLeft(text(failure)).dy;
    expect(above, lessThan(tester.getTopLeft(text(checked)).dy));
    expect(text(reservedLine), findsOneWidget);
    expect(text(unprovenLine), findsNothing);
    expect(text(azure[2]), findsOneWidget);
  });

  testWidgets("shows a failure alone if no check passed", (tester) async {
    final failed = FailedCheckView(at: later, error: "Timed out.");
    await open(tester, verification(keyHost: HostCheckView(failed: failed)));
    expect(
      text(
        "The last check, on Dec 8, 10:30\u202fAM, failed. Reason: Timed out. "
        "This device has given that host nothing since.",
      ),
      findsOneWidget,
    );
    expect(text(keyHostUnchecked), findsNothing);
  });

  testWidgets("says a development build trusts any host", (tester) async {
    await open(tester, verification(cloudHome: passed()));
    expect(text(checked), findsOneWidget);
    expect(
      text(
        "This development build's hosts send fake reports, so the build trusts "
        "any host.",
      ),
      findsOneWidget,
    );
    expect(text(azure[0]), findsNothing);
  });

  testWidgets("says a build without a log trusts any release", (tester) async {
    await open(tester, verification(cloudHome: passed(proof(release: null))));
    expect(text("This development build trusts any release."), findsOneWidget);
    expect(text(azure[2]), findsNothing);
    expect(text(azure[4]), findsNothing);
    expect(text(azure[5]), findsOneWidget);
  });

  testWidgets("speaks of a computer only on an account that has one", (
    tester,
  ) async {
    await open(tester, verification(computer: true));
    expect(text("A COMPUTER OF YOURS"), findsOneWidget);
    expect(text(computer), findsOneWidget);
  });

  testWidgets("names the release log it trusts, closed", (tester) async {
    const log = ReleaseLogView(name: "lexe.cloud/log", key: "abab");
    await open(tester, verification(log: log));
    expect(text("abab"), findsNothing);
    await tester.tap(text("What this app trusts"));
    await tester.pumpAndSettle();
    expect(text("lexe.cloud/log"), findsOneWidget);
    expect(find.widgetWithText(SelectableText, "abab"), findsOneWidget);
  });

  test("links out to lexe.cloud's pages, and the release once checked", () {
    String links(VerificationView view) => verificationLinks(
      view,
    ).map((link) => "${link.label} ${link.url}").join("; ");
    expect(
      links(verification()),
      "Verify a host https://lexe.cloud.test/verify; "
      "The release log https://lexe.cloud.test/transparency",
    );
    expect(
      links(verification(cloudHome: passed(proof()))),
      endsWith("; Rebuild this release https://lexe.cloud.test/releases/0.4.2"),
    );
  });

  test("links to the release only by the app's own rule too", () {
    String? rebuild(String link) {
      final release = ReleaseView(
        date: "2026-12-01",
        revision: "4f1c2a9e7b3d",
        image: "5a5a",
        link: link,
      );
      final view = verification(cloudHome: passed(proof(release: release)));
      return verificationLinks(
        view,
      ).where((link) => link.label == "Rebuild this release").firstOrNull?.url;
    }

    const good = "https://lexe.cloud.test/releases/0.4.2";
    expect(rebuild(good), good);
    expect(rebuild("https://lexe.cloud.test/a b"), isNull);
    expect(rebuild("https:lexe.cloud.test"), isNull);
    expect(rebuild("http://lexe.cloud.test/releases/0.4.2"), isNull);
  });

  testWidgets("names the release from which the cloud home reports", (
    tester,
  ) async {
    await open(tester, verification());
    expect(text("THE MODELS"), findsOneWidget);
    expect(text(models), findsOneWidget);
    expect(
      text(
        "Cloud hasn't reported its checker to this device yet. From lexe.cloud "
        "release 0.0.53 on, Cloud reports its checker when this device "
        "connects to Cloud.",
      ),
      findsOneWidget,
    );
    expect(unreported("0.0.60"), contains("release 0.0.60 on,"));
    expect(text("Models"), findsNothing);
  });

  testWidgets("shows a verified report, its measurements closed", (
    tester,
  ) async {
    await open(tester, verification(enclaves: enclaves()));
    expect(text(models), findsOneWidget);
    expect(text(reported), findsOneWidget);
    expect(text("Models"), findsOneWidget);
    expect(text("Web search"), findsNothing);
    for (final line in verified) {
      expect(text(line), findsOneWidget);
    }
    expect(text("9393"), findsNothing);
    await tester.tap(text("Measurements"));
    await tester.pumpAndSettle();
    expect(text("Release digest"), findsOneWidget);
    expect(find.widgetWithText(SelectableText, "d0d0"), findsOneWidget);
  });

  testWidgets("links to Tinfoil's release beside its line", (tester) async {
    final link = find.widgetWithText(TextButton, "Tinfoil's release");
    await open(tester, verification(enclaves: enclaves()));
    expect(link, findsOneWidget);
    final line = tester.getTopLeft(text(verified[1])).dy;
    expect(tester.getTopLeft(link).dy, greaterThan(line));
    expect(
      tester.getTopLeft(link).dy,
      lessThan(tester.getTopLeft(text(verified[2])).dy),
    );

    final script = report(releaseLink: "javascript:alert(1)");
    final check = VerifiedEnclaveCheckView(report: script);
    await open(tester, verification(enclaves: enclaves(check: check)));
    expect(link, findsNothing);

    final untagged = report(release: null, releaseLink: null);
    final bare = VerifiedEnclaveCheckView(report: untagged);
    await open(tester, verification(enclaves: enclaves(check: bare)));
    expect(link, findsNothing);
    expect(
      text("The enclave runs Tinfoil's published code: $repo."),
      findsOneWidget,
    );
  });

  testWidgets("shows web search's report after the models'", (tester) async {
    const host = "websearch.tinfoil.sh";
    final summary = report(host: host, proxy: null);
    final search = VerifiedEnclaveCheckView(report: summary);
    await open(tester, verification(enclaves: enclaves(search: search)));
    final top = tester.getTopLeft(text("Models")).dy;
    expect(tester.getTopLeft(text("Web search")).dy, greaterThan(top));
    expect(
      text(
        "Cloud's checker verified Tinfoil's enclave at $host, on "
        "Dec 8, 9:02\u202fAM.",
      ),
      findsOneWidget,
    );
  });

  testWidgets("says each other state of a checker", (tester) async {
    final states = <(EnclaveCheckView, String)>[
      (
        const CheckingEnclaveCheckView(),
        "Cloud's checker is verifying Tinfoil's enclave.",
      ),
      (const FailedEnclaveCheckView(), modelsFailed),
      (
        const DirectEnclaveCheckView(),
        "Cloud sends to the provider directly, with no checker.",
      ),
      (
        const UnknownEnclaveCheckView(),
        "Cloud reported a state that this version of the app can't show. "
            "Update the app.",
      ),
    ];
    for (final (check, line) in states) {
      await open(tester, verification(enclaves: enclaves(check: check)));
      expect(text(line), findsOneWidget);
      expect(text(verified[0]), findsNothing);
    }
  });

  testWidgets("says a failed search checker fails only searches", (
    tester,
  ) async {
    const search = FailedEnclaveCheckView();
    await open(tester, verification(enclaves: enclaves(search: search)));
    expect(text("Web search"), findsOneWidget);
    expect(text(modelsFailed), findsNothing);
    expect(
      text(
        "Cloud has no report from its checker. Nothing goes to the search "
        "server unchecked, so if the checker has failed, searches fail until "
        "the checker recovers.",
      ),
      findsOneWidget,
    );
  });
}
