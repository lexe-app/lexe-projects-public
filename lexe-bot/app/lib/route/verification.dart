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
        TcbView,
        UnknownEnclaveCheckView,
        UpToDateTcbView,
        VerificationView,
        VerifiedEnclaveCheckView;
import 'package:flutter/material.dart' hide Intent;
import 'package:lexe_bot/connections.dart' show listed, sentence;
import 'package:lexe_bot/date_format.dart' as date_format;
import 'package:lexe_bot/style.dart'
    show Fonts, FontsOf, LxIcons, LxPalette, Space;
import 'package:lexe_bot/widget/components.dart'
    show AddressText, PartTitle, WholeWords;
import 'package:lexe_bot/widget/markdown.dart' show openLink, pageLink;

const verificationIntro =
    "Cloud runs on lexe.cloud inside a confidential VM, whose hardware keeps "
    "the VM's memory and disk from whoever runs the server, Lexe included. "
    "Before this device gives Cloud the key, it checks the VM for itself. "
    "Below is what this device checked.";

const cloudHomeUnchecked =
    "This device hasn't checked Cloud's host yet. This device checks the "
    "host every time it wakes Cloud.";

const keyService =
    "So that routines can run while your devices are off, this device gives "
    "Cloud's key to lexe.cloud's key service. The key service runs in a "
    "confidential VM of its own, and this device first checks that VM the "
    "same way.";

const keyHostUnchecked =
    "This device hasn't given Cloud's key to the key service, so it hasn't "
    "checked the key service's host.";

const models =
    "What you send a model leaves Cloud only through a checker that is part "
    "of the lexe.cloud release on Cloud's host. Before sending anything, the "
    "checker verifies that Tinfoil's enclave runs Tinfoil's published code on "
    "confidential hardware. Then the checker encrypts your request to that "
    "enclave, and that enclave verifies the model's enclave before passing "
    "your request on. Inside those enclaves your prompt is in the clear, and "
    "nobody outside the enclaves sees your prompt. This device checked "
    "Cloud's host but doesn't check Tinfoil's enclave itself, so it shows "
    "what Cloud last reported.";

const servers =
    "Lexe's servers keep your chats, settings, routines and your agent's "
    "memory only sealed, under a key that only your devices and your homes "
    "hold. What Lexe's servers can read is what running your account takes: "
    "the account's number and email address, your plan, payments and "
    "credit, how many tokens each home used of each model each day, which "
    "homes you have and a computer's name, when a routine next starts a "
    "home, and the size and time of each sealed record. A wallet you connect "
    "to pay is kept where Lexe's servers can use the wallet to renew your "
    "plan.";

const computer =
    "A computer you added runs lexe.bot outside any confidential VM. Nothing "
    "on this page checks that computer, so lexe.bot on that computer is as "
    "private as that computer is. The computer's key stays on the computer.";

const checkYourself =
    "lexe.cloud publishes every release it runs, and how to rebuild each "
    "release from source, so you can check what this app shows.";

/// What the page says until the cloud home reports, from release `since`.
String unreported(String since) =>
    "Cloud hasn't reported its checker to this device yet. From lexe.cloud "
    "release $since on, Cloud reports its checker when this device connects "
    "to Cloud.";

/// A link out, to lexe.cloud's own pages or to Tinfoil's release.
typedef Link = ({String label, String url});

/// A fact that a check proved, with the host it names, the measurements it
/// vouches for, and a link to where it can be compared.
typedef Fact = ({
  String text,
  String? host,
  List<MeasurementView>? measurements,
  Link? link,
});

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
HostLines _hostLines(HostCheckView check, String unchecked) {
  final at = date_format.formatDayAndTime;
  final failed = check.failed;
  final failedLine = failed == null
      ? null
      : "The last check, on ${at(failed.at)}, failed. Reason: "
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
ModelsLines _modelsLines(VerificationView view) {
  final enclaves = view.enclaves;
  if (enclaves == null) {
    return (reported: unreported(view.enclavesSince), services: const []);
  }
  final at = date_format.formatDayAndTime;
  final search = enclaves.search;
  return (
    reported: "Reported by Cloud on ${at(enclaves.at)}.",
    services: [
      _serviceLines("Models", enclaves.models, _modelsFailed("Cloud"), at),
      if (search != null)
        _serviceLines("Web search", search, _searchFailed, at),
    ],
  );
}

/// What `name`'s checker of the models reports in this page's words, while
/// it hasn't verified; null once it has.
String? modelsState(EnclaveCheckView check, String name) =>
    _checkState(check, _modelsFailed(name), name);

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
      "The host's virtual TPM records that the host is a key host and has "
      "run no cloud home since it started, and the hardware report covers "
      "that record.",
  host: null,
  measurements: null,
  link: null,
);

/// A development build's check, whose hosts' evidence is fake.
const Fact _devHost = (
  text:
      "This development build's hosts send fake reports, so the build "
      "trusts any host.",
  host: null,
  measurements: null,
  link: null,
);

/// That `name`'s checker of the models failed, or may have.
String _modelsFailed(String name) =>
    "$name has no report from its checker. Nothing goes to a model "
    "unchecked, so if the checker has failed, the agent can't answer until "
    "the checker recovers.";

/// That a cloud home's checker of web search failed, or may have.
const _searchFailed =
    "Cloud has no report from its checker. Nothing goes to the search server "
    "unchecked, so if the checker has failed, searches fail until the "
    "checker recovers.";

/// What a service's checker last verified; `failed` says it failed.
ServiceLines _serviceLines(
  String heading,
  EnclaveCheckView check,
  String failed,
  String Function(int ms) at,
) {
  final state = _checkState(check, failed);
  final warning = check is FailedEnclaveCheckView;
  return (
    heading: heading,
    state: state == null ? null : (text: state, warning: warning),
    facts: check is VerifiedEnclaveCheckView
        ? _reportFacts(check.report, at)
        : const [],
  );
}

/// What `name`'s checker reports of a service while it hasn't verified;
/// `failed` says it failed. Null once it has verified.
String? _checkState(
  EnclaveCheckView check,
  String failed, [
  String name = "Cloud",
]) => switch (check) {
  VerifiedEnclaveCheckView() => null,
  CheckingEnclaveCheckView() =>
    "$name's checker is verifying Tinfoil's enclave.",
  FailedEnclaveCheckView() => failed,
  DirectEnclaveCheckView() =>
    "$name sends to the provider directly, with no checker.",
  UnknownEnclaveCheckView() =>
    "$name reported a state that this version of the app can't show. "
        "Update the app.",
};

/// What a checker verified of an enclave, its measurements last.
List<Fact> _reportFacts(EnclaveReportView report, String Function(int ms) at) {
  final proxy = report.proxy;
  final checker = proxy == null ? "" : " ($proxy)";
  final tag = report.release;
  final release = tag == null ? "" : ", release $tag";
  final link = _httpsLink(report.releaseLink);
  return [
    _fact(
      "Cloud's checker$checker verified Tinfoil's enclave at "
      "${report.host}, on ${at(report.verifiedAt)}.",
      host: report.host,
    ),
    (
      text:
          "The enclave runs Tinfoil's published code: ${report.repo}$release.",
      host: null,
      measurements: null,
      link: link == null ? null : (label: "Tinfoil's release", url: link),
    ),
    (
      text: "Requests are encrypted to that enclave's key.",
      host: null,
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

Fact _fact(String text, {String? host}) =>
    (text: text, host: host, measurements: null, link: null);

/// What `proof` proved, in the order a person would check it.
List<Fact> _proofFacts(ProofView proof) {
  final signed = proof.vtpm
      ? "Intel signed the host's hardware report, and Microsoft signed the "
            "host's virtual TPM"
      : "Intel signed the host's hardware report";
  final release = proof.release;
  return [
    _fact("$signed, so the host is a confidential VM."),
    _fact(
      "The connection's key is part of the hardware report, so the "
      "connection ends inside that VM.",
    ),
    if (proof.keyHostRole) _keyHostRole,
    if (release == null)
      _fact("This development build trusts any release.")
    else ...[
      _fact(
        "The host runs lexe.cloud release ${proof.version} of "
        "${release.date}, built from public source at ${release.revision}.",
      ),
      _fact(
        "That release is in lexe.cloud's public release log, and lexe.cloud "
        "sent no revocation of that release.",
      ),
      (
        text: "The host's measurements match that release.",
        host: null,
        measurements: proof.measurements,
        link: null,
      ),
    ],
    _fact(_tcbLine(proof.tcb)),
    if (proof.desktopWake case final reserved?)
      _fact(
        reserved
            ? "This check proved the VM had reserved the desktop for this "
                  "account. The proof covered only that boot."
            : "This desktop check passed without proof of a reservation for "
                  "this account.",
      ),
  ];
}

String _tcbLine(TcbView tcb) => switch (tcb) {
  UpToDateTcbView() => "Intel lists the host's firmware as up to date.",
  AdvisoriesTcbView(:final ids) =>
    "Intel lists advisories for the host's firmware level, which lexe.cloud "
        "accepts${ids.isEmpty ? "" : ": ${listed(ids)}"}.",
};

/// A subsection of "Verification": its title and what is under it.
typedef VerificationPart = ({String title, List<Widget> lines});

/// The cards that explain `view` under [verificationIntro].
List<VerificationPart> verificationParts(VerificationView view) => [
  (
    title: "Cloud",
    lines: _host(_hostLines(view.cloudHome, cloudHomeUnchecked)),
  ),
  (
    title: "The key service",
    lines: [
      const _Paragraph(keyService),
      ..._host(_hostLines(view.keyHost, keyHostUnchecked)),
    ],
  ),
  (
    title: "The models",
    lines: [const _Paragraph(models), ..._models(_modelsLines(view))],
  ),
  (title: "What Lexe's servers hold", lines: const [_Paragraph(servers)]),
  if (view.computer)
    (title: "A computer of yours", lines: const [_Paragraph(computer)]),
  (
    title: "Check for yourself",
    lines: [
      const _Paragraph(checkYourself),
      // Each row has its own room above and below its words.
      Column(
        children: [
          for (final link in verificationLinks(view))
            ListTile(
              title: Text(link.label),
              trailing: const Icon(LxIcons.openElsewhere, size: 18),
              minTileHeight: 44,
              onTap: () => unawaited(openLink(link.url)),
            ),
          if (view.log case final log?)
            _Closed("What this app trusts", [
              ("Release log", log.name),
              ("Public key", log.key),
            ]),
        ],
      ),
    ],
  ),
];

List<Widget> _host(HostLines lines) => [
  if (lines.failed case final failed?) _Paragraph(failed, warning: true),
  if (lines.checked case final checked?) _Paragraph(checked, muted: false),
  for (final fact in lines.facts) _FactRow(fact),
];

List<Widget> _models(ModelsLines lines) => [
  _Paragraph(lines.reported, muted: false),
  for (final (i, service) in lines.services.indexed) ...[
    _Heading(
      service.heading,
      afterFacts: i > 0 && lines.services[i - 1].facts.isNotEmpty,
    ),
    if (service.state case final state?)
      _Paragraph(state.text, muted: false, warning: state.warning),
    for (final fact in service.facts) _FactRow(fact),
  ],
];

/// A service's heading in "The models".
class _Heading extends StatelessWidget {
  const _Heading(this.text, {required this.afterFacts});

  final String text;

  /// Whether facts come before it, not a paragraph, which has some of the
  /// room under it already.
  final bool afterFacts;

  @override
  Widget build(BuildContext context) => Padding(
    // Further from what is above it than from its own facts.
    padding: EdgeInsets.only(
      top: this.afterFacts ? Space.s300 : Space.s200,
      bottom: Space.s100,
    ),
    child: PartTitle(this.text),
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
      padding: const EdgeInsets.only(bottom: Space.s100),
      child: Text(
        this.text,
        style: context.fonts.fontUI.copyWith(
          color: color,
          fontSize: Fonts.size200,
          height: 1.5,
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
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Semantics(
          label: "Passed",
          child: Icon(LxIcons.approve, size: 18, color: p.fgSecondary),
        ),
        const SizedBox(width: Space.s200),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              AddressText(
                this.fact.text,
                host: this.fact.host,
                style: context.fonts.fontUI.copyWith(
                  fontSize: Fonts.size200,
                  height: 1.5,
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
                ]),
            ],
          ),
        ),
      ],
    );
  }
}

/// A list of names and values, closed until opened: each value in a
/// fixed-width face, selectable.
class _Closed extends StatelessWidget {
  const _Closed(this.title, this.entries);

  final String title;
  final List<(String, String)> entries;

  @override
  Widget build(BuildContext context) {
    final p = LxPalette.of(context);
    return ExpansionTile(
      title: WholeWords(
        this.title,
        style: context.fonts.fontUI.copyWith(
          color: p.fgSecondary,
          fontSize: Fonts.size200,
          height: 1.5,
        ),
      ),
      minTileHeight: 44,
      tilePadding: EdgeInsets.zero,
      childrenPadding: const EdgeInsets.only(bottom: Space.s200),
      expandedAlignment: AlignmentDirectional.topStart,
      expandedCrossAxisAlignment: CrossAxisAlignment.start,
      shape: const Border(),
      collapsedShape: const Border(),
      children: [
        for (final (name, value) in this.entries) ...[
          Text(
            name,
            style: context.fonts.fontUI.copyWith(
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
