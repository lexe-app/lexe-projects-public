// "Verification": what this device checked of the hosts that the cloud
// home's key goes to, and what the cloud home last reported of the checkers
// that verify Tinfoil's enclaves. Every value it shows is one a check
// passed, the release log this build pins, or the cloud home's report.

import 'dart:async' show unawaited;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart'
    show
        AdvisoriesTcbView,
        CheckingEnclaveCheckView,
        DirectEnclaveCheckView,
        EnclaveCheckView,
        EnclaveReportView,
        FailedEnclaveCheckView,
        HostCheckView,
        MeasurementView,
        ProofView,
        ReadySessionView,
        TcbView,
        UnknownEnclaveCheckView,
        UpToDateTcbView,
        VerificationView,
        VerifiedEnclaveCheckView;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/connections.dart' show listed, sentence;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/store.dart' show ClientStore;
import 'package:lexe_bot/style.dart' show Fonts, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show ScrollableSinglePageBody, SectionLabel, openPage;
import 'package:lexe_bot/widget/markdown.dart' show openLink, pageLink;

/// Opens "Verification": a page on a phone, a dialog on a wide screen.
Future<void> openVerification(BuildContext context, ClientStore store) =>
    openPage(
      context,
      (inDialog) => VerificationPage(store: store, inDialog: inDialog),
    );

const verificationIntro =
    "Your cloud home runs on lexe.cloud inside a confidential VM: hardware "
    "that keeps its memory and disk from whoever runs the machine, Lexe "
    "included. Before this device gives the home its key, it checks that for "
    "itself. This is what it checked.";

const cloudHomeUnchecked =
    "This device hasn't checked your cloud home's host yet. It does every "
    "time it wakes your cloud home.";

const keyService =
    "So that routines can run while your devices are away, this device leaves "
    "your cloud home's key with lexe.cloud's key service. That service runs "
    "in a confidential VM of its own, and this device checks it the same way "
    "first.";

const keyHostUnchecked =
    "This device hasn't left the key there, so it hasn't checked that host.";

const models =
    "What you send a model leaves your cloud home only through a checker that "
    "is part of its host's lexe.cloud release. Before it sends anything, the "
    "checker verifies that Tinfoil's enclave runs Tinfoil's published code on "
    "confidential hardware, and seals your request to that enclave, which "
    "passes it to the model's enclave once it has verified that one itself. "
    "Inside those enclaves your prompt is in the clear, and nobody outside "
    "them sees it. This device doesn't check Tinfoil's enclave itself: it "
    "shows what your cloud home, whose host it checked, last reported.";

const servers =
    "Lexe's servers keep your chats, settings, routines and your agent's "
    "memory only sealed, under a key that only your devices and your homes "
    "hold. What they can read is what running your account takes: its number "
    "and email address, your plan, payments and credit, how many tokens each "
    "home used of each model each day, which homes you have and a computer's "
    "name, when a routine next starts a home, and the size and time of each "
    "sealed record. A wallet you connect to pay is kept where they can use "
    "it, to renew your plan.";

const computer =
    "A computer you added runs lexe.bot on your own machine. It is not a "
    "confidential VM, and nothing on this page vouches for it: it is as "
    "private as that machine is. Its key stays on it.";

const checkYourself =
    "lexe.cloud publishes every release it runs, and how to rebuild one from "
    "source. You don't have to take this app's word.";

/// What the page says until the cloud home reports, from release `since`.
String unreported(String since) =>
    "Your cloud home hasn't reported its checker to this device yet. It does "
    "when this device connects to it, from lexe.cloud release $since on.";

/// A link out, to lexe.cloud's own pages or to Tinfoil's release.
typedef Link = ({String label, String url});

/// A fact that a check proved, with the measurements it vouches for, and a
/// link to where it can be compared.
typedef Fact = ({String text, List<MeasurementView>? measurements, Link? link});

/// What a service's checker last verified, as the cloud home reported it:
/// its state unless it verified, a warning if it failed, and what it
/// verified if it did.
typedef ServiceLines = ({
  String heading,
  ({String text, bool warning})? state,
  List<Fact> facts,
});

/// What the cloud home last reported of its checkers: when it reported, or
/// that it hasn't yet, and each service's checker.
typedef ModelsLines = ({String reported, List<ServiceLines> services});

/// A host's last check, in the lines the page shows: the check that failed
/// after the last good one, when the last good check was made or that none
/// was, and what it proved.
typedef HostLines = ({String? failed, String? checked, List<Fact> facts});

/// The lines of `check`; `unchecked` is what they say before any check.
HostLines hostLines(HostCheckView check, String unchecked, {DateTime? now}) {
  String at(int ms) => date_format.formatDayAndTime(ms, now: now);
  final failed = check.failed;
  final failedLine = failed == null
      ? null
      : "The last check, on ${at(failed.at)}, failed: "
            "${sentence(failed.error)} This device has given that host "
            "nothing since.";
  final passed = check.passed;
  if (passed == null) {
    return (
      failed: failedLine,
      checked: failedLine == null ? unchecked : null,
      facts: const [],
    );
  }
  final proof = passed.proof;
  return (
    failed: failedLine,
    checked: "Checked by this device on ${at(passed.at)}.",
    facts: proof == null ? [_devHost] : _proofFacts(proof),
  );
}

/// The lines of the cloud home's last report of its checkers, if it has
/// reported.
ModelsLines modelsLines(VerificationView view, {DateTime? now}) {
  final enclaves = view.enclaves;
  if (enclaves == null) {
    return (reported: unreported(view.enclavesSince), services: const []);
  }
  String at(int ms) => date_format.formatDayAndTime(ms, now: now);
  final search = enclaves.search;
  return (
    reported: "Reported by your cloud home on ${at(enclaves.at)}.",
    services: [
      _serviceLines("Models", enclaves.models, _modelsFailed, at),
      if (search != null)
        _serviceLines("Web search", search, _searchFailed, at),
    ],
  );
}

/// The links out: lexe.cloud's pages, and the cloud home's release, if it is
/// an `https` address that the app's [pageLink] accepts too.
List<Link> verificationLinks(VerificationView view) {
  final release = _httpsLink(view.cloudHome.passed?.proof?.release?.link);
  return [
    (label: "Verify a host", url: view.verifyUrl),
    (label: "The release log", url: view.logUrl),
    if (release != null) (label: "Rebuild this release", url: release),
  ];
}

/// That the key service's host has been one since it started.
const Fact _keyHostRole = (
  text:
      "It is a key host and has run no cloud home since it started: its "
      "virtual TPM records that, and the hardware report covers the record.",
  measurements: null,
  link: null,
);

/// A development build's check, whose hosts' evidence is fake.
const Fact _devHost = (
  text:
      "This build trusts any host: it is a development build, and its hosts' "
      "reports are fake.",
  measurements: null,
  link: null,
);

/// That a cloud home's checker of the models failed, or may have.
const _modelsFailed =
    "Your cloud home has no report from its checker. If the checker has "
    "failed, turns fail until it recovers: nothing goes to a model unchecked.";

/// That a cloud home's checker of web search failed, or may have.
const _searchFailed =
    "Your cloud home has no report from its checker. If the checker has "
    "failed, searches fail until it recovers: nothing goes to the search "
    "server unchecked.";

/// What a service's checker last verified; `failed` says it failed.
ServiceLines _serviceLines(
  String heading,
  EnclaveCheckView check,
  String failed,
  String Function(int ms) at,
) {
  ServiceLines state(String text, {bool warning = false}) => (
    heading: heading,
    state: (text: text, warning: warning),
    facts: const [],
  );
  return switch (check) {
    VerifiedEnclaveCheckView(:final report) => (
      heading: heading,
      state: null,
      facts: _reportFacts(report, at),
    ),
    CheckingEnclaveCheckView() => state(
      "Its checker is verifying Tinfoil's enclave.",
    ),
    FailedEnclaveCheckView() => state(failed, warning: true),
    DirectEnclaveCheckView() => state(
      "Your cloud home sends to its provider directly, with no checker.",
    ),
    UnknownEnclaveCheckView() => state(
      "Your cloud home reported something this app doesn't know yet. Update "
      "the app.",
    ),
  };
}

/// What a checker verified of an enclave, its measurements last.
List<Fact> _reportFacts(EnclaveReportView report, String Function(int ms) at) {
  final tag = report.release;
  final release = tag == null ? "" : ", release $tag";
  final link = _httpsLink(report.releaseLink);
  return [
    _fact(
      "Its checker (${report.proxy}) verified Tinfoil's enclave at "
      "${report.host}, on ${at(report.verifiedAt)}.",
    ),
    (
      text:
          "The enclave runs Tinfoil's published code: ${report.repo}$release.",
      measurements: null,
      link: link == null ? null : (label: "Tinfoil's release", url: link),
    ),
    (
      text: "Requests are sealed to that enclave's key.",
      measurements: report.measurements,
      link: null,
    ),
  ];
}

/// `link`, if it is an `https` address that the app's [pageLink] accepts.
String? _httpsLink(String? link) => switch (link) {
  final link? when link.toLowerCase().startsWith("https:") => pageLink(link),
  _ => null,
};

Fact _fact(String text) => (text: text, measurements: null, link: null);

/// What `proof` proved, in the order a person would check it.
List<Fact> _proofFacts(ProofView proof) {
  final signed = proof.vtpm
      ? "its hardware report is signed by Intel, and its virtual TPM by "
            "Microsoft."
      : "its hardware report is signed by Intel.";
  final release = proof.release;
  return [
    _fact("The host is a confidential VM: $signed"),
    _fact(
      "The connection ends inside that VM: its key is part of the hardware "
      "report.",
    ),
    if (proof.keyHostRole) _keyHostRole,
    if (release == null)
      _fact("This build trusts any release: it is a development build.")
    else ...[
      _fact(
        "It runs lexe.cloud release ${proof.version} of ${release.date}, "
        "built from public source at ${release.revision}.",
      ),
      _fact(
        "That release is in lexe.cloud's public release log, and lexe.cloud "
        "sent no revocation of it.",
      ),
      (
        text: "Its measurements are that release's.",
        measurements: proof.measurements,
        link: null,
      ),
    ],
    _fact(_tcbLine(proof.tcb)),
  ];
}

String _tcbLine(TcbView tcb) => switch (tcb) {
  UpToDateTcbView() => "Intel lists its firmware as up to date.",
  AdvisoriesTcbView(:final ids) =>
    "Intel lists advisories for its firmware level, which lexe.cloud "
        "accepts${ids.isEmpty ? "" : ": ${listed(ids)}"}.",
};

class VerificationPage extends StatelessWidget {
  const VerificationPage({
    super.key,
    required this.store,
    this.inDialog = false,
    this.now,
  });

  final ClientStore store;

  /// Shown in a dialog, which closes, rather than a page, which goes back.
  final bool inDialog;

  /// The time the page reads checks' times against; the clock's if null.
  final DateTime? now;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return Scaffold(
      backgroundColor: this.inDialog ? p.surface : p.background,
      appBar: AppBar(
        backgroundColor: this.inDialog ? p.surface : p.background,
        title: const Text("Verification"),
        automaticallyImplyLeading: false,
        leading: IconButton(
          tooltip: "Close",
          onPressed: () => Navigator.of(context).pop(),
          icon: Icon(this.inDialog ? LxIcons.close : LxIcons.back),
        ),
      ),
      body: ListenableBuilder(
        listenable: Listenable.merge([this.store.session, this.store.settings]),
        builder: (context, _) {
          final view = this.store.settings.value?.verification;
          // Locked or signed out, which the app's gate shows instead.
          if (this.store.session.value is! ReadySessionView || view == null) {
            return const SizedBox.shrink();
          }
          return ScrollableSinglePageBody(
            useFullWidth: this.inDialog,
            padding: EdgeInsets.zero,
            body: this._sections(context, view),
          );
        },
      ),
    );
  }

  List<Widget> _sections(BuildContext context, VerificationView view) {
    final now = this.now;
    return [
      const _Paragraph(verificationIntro),
      const SectionLabel("YOUR CLOUD HOME"),
      ...this._host(hostLines(view.cloudHome, cloudHomeUnchecked, now: now)),
      const SectionLabel("THE KEY SERVICE"),
      const _Paragraph(keyService),
      ...this._host(hostLines(view.keyHost, keyHostUnchecked, now: now)),
      const SectionLabel("THE MODELS"),
      const _Paragraph(models),
      ...this._models(modelsLines(view, now: now)),
      const SectionLabel("WHAT LEXE'S SERVERS HOLD"),
      const _Paragraph(servers),
      if (view.computer) ...[
        const SectionLabel("A COMPUTER OF YOURS"),
        const _Paragraph(computer),
      ],
      const SectionLabel("CHECK IT YOURSELF"),
      const _Paragraph(checkYourself),
      for (final link in verificationLinks(view))
        ListTile(
          title: Text(link.label),
          trailing: const Icon(LxIcons.openElsewhere, size: 18),
          onTap: () => unawaited(openLink(link.url)),
        ),
      if (view.log case final log?)
        _Closed("What this app trusts", [
          ("Release log", log.name),
          ("Public key", log.key),
        ]),
      const SizedBox(height: Space.s600),
    ];
  }

  List<Widget> _host(HostLines lines) => [
    if (lines.failed case final failed?) _Paragraph(failed, warning: true),
    if (lines.checked case final checked?) _Paragraph(checked, muted: false),
    for (final fact in lines.facts) _FactRow(fact),
  ];

  List<Widget> _models(ModelsLines lines) => [
    _Paragraph(lines.reported, muted: false),
    for (final service in lines.services) ...[
      _Heading(service.heading),
      if (service.state case final state?)
        _Paragraph(state.text, muted: false, warning: state.warning),
      for (final fact in service.facts) _FactRow(fact),
    ],
  ];
}

/// A service's heading in "The models".
class _Heading extends StatelessWidget {
  const _Heading(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      Space.s400,
      Space.s200,
      Space.s400,
      Space.s100,
    ),
    child: Text(
      this.text,
      style: Fonts.fontUI.copyWith(
        fontSize: Fonts.size200,
        fontWeight: FontWeight.w600,
      ),
    ),
  );
}

/// A paragraph of the page, muted unless it says what a check found.
class _Paragraph extends StatelessWidget {
  const _Paragraph(this.text, {this.muted = true, this.warning = false});

  final String text;
  final bool muted;
  final bool warning;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final color = this.warning
        ? p.warning
        : (this.muted ? p.fgSecondary : p.foreground);
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        Space.s400,
        Space.s100,
        Space.s400,
        Space.s200,
      ),
      child: Text(
        this.text,
        style: Fonts.fontUI.copyWith(
          color: color,
          fontSize: Fonts.size200,
          height: 1.4,
        ),
      ),
    );
  }
}

/// A fact that a check proved, marked as passed, with its measurements
/// closed under it.
class _FactRow extends StatelessWidget {
  const _FactRow(this.fact);

  final Fact fact;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final measurements = this.fact.measurements;
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        Space.s400,
        Space.s100,
        Space.s400,
        Space.s100,
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Semantics(
            label: "Passed",
            child: Icon(LxIcons.approve, size: 18, color: p.success),
          ),
          const SizedBox(width: Space.s200),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  this.fact.text,
                  style: Fonts.fontUI.copyWith(
                    fontSize: Fonts.size200,
                    height: 1.4,
                  ),
                ),
                if (this.fact.link case final link?)
                  TextButton.icon(
                    onPressed: () => unawaited(openLink(link.url)),
                    icon: const Icon(LxIcons.openElsewhere, size: 16),
                    label: Text(link.label),
                    style: TextButton.styleFrom(
                      foregroundColor: p.link,
                      minimumSize: const Size(0, 36),
                      padding: EdgeInsets.zero,
                      visualDensity: VisualDensity.compact,
                    ),
                  ),
                if (measurements != null)
                  _Closed("Measurements", [
                    for (final m in measurements) (m.name, m.value),
                  ], inset: false),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// A list of names and values, closed until opened: each value in a
/// fixed-width face, selectable.
class _Closed extends StatelessWidget {
  const _Closed(this.title, this.entries, {this.inset = true});

  final String title;
  final List<(String, String)> entries;

  /// Whether it keeps the page's margins, which a fact's list already has.
  final bool inset;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    final margin = this.inset ? Space.s400 : 0.0;
    return ExpansionTile(
      title: Text(
        this.title,
        style: Fonts.fontUI.copyWith(
          color: p.fgSecondary,
          fontSize: Fonts.size200,
        ),
      ),
      tilePadding: EdgeInsets.symmetric(horizontal: margin),
      childrenPadding: EdgeInsets.fromLTRB(margin, 0, margin, Space.s200),
      expandedCrossAxisAlignment: CrossAxisAlignment.start,
      shape: const Border(),
      collapsedShape: const Border(),
      children: [
        for (final (name, value) in this.entries) ...[
          Text(
            name,
            style: Fonts.fontUI.copyWith(
              color: p.fgSecondary,
              fontSize: Fonts.size100,
            ),
          ),
          SelectableText(
            value,
            style: Fonts.fontMono.copyWith(fontSize: Fonts.size100),
          ),
          const SizedBox(height: Space.s100),
        ],
      ],
    );
  }
}
