/**
 * Settings' "Verification": what this device checked of the hosts that the
 * cloud home's key goes to, and what the cloud home last reported of the
 * checkers that verify Tinfoil's enclaves. Every value it shows is one a
 * check passed, the release log this build pins, or the cloud home's report.
 */

import type {
  EnclaveCheckView,
  EnclaveReportView,
  HomeView,
  HostCheckView,
  MeasurementView,
  ProofView,
  SettingsView,
  TcbView,
  VerificationView,
} from "../../wasm/lexe_bot_wasm.js";
import { pageUrl } from "../chat/markdown";
import { dayAndTime, listed, sentence, whenAgo } from "../lib/format";

export const INTRO =
  "Your cloud home runs on lexe.cloud inside a confidential VM: hardware " +
  "that keeps its memory and disk from whoever runs the machine, Lexe " +
  "included. Before this device gives the home its key, it checks that for " +
  "itself. This is what it checked.";

export const CLOUD_HOME_UNCHECKED =
  "This device hasn't checked your cloud home's host yet. It does every " +
  "time it wakes your cloud home.";

export const KEY_SERVICE =
  "So that routines can run while your devices are away, this device leaves " +
  "your cloud home's key with lexe.cloud's key service. That service runs " +
  "in a confidential VM of its own, and this device checks it the same way " +
  "first.";

export const KEY_HOST_UNCHECKED =
  "This device hasn't left the key there, so it hasn't checked that host.";

export const MODELS =
  "What you send a model leaves your cloud home only through a checker that " +
  "is part of its host's lexe.cloud release. Before it sends anything, the " +
  "checker verifies that Tinfoil's enclave runs Tinfoil's published code on " +
  "confidential hardware, and seals your request to that enclave, which " +
  "passes it to the model's enclave once it has verified that one itself. " +
  "Inside those enclaves your prompt is in the clear, and nobody outside " +
  "them sees it. This device doesn't check Tinfoil's enclave itself: it " +
  "shows what your cloud home, whose host it checked, last reported.";

export const SERVERS =
  "Lexe's servers keep your chats, settings, routines and your agent's " +
  "memory only sealed, under a key that only your devices and your homes " +
  "hold. What they can read is what running your account takes: its number " +
  "and email address, your plan, payments and credit, how many tokens each " +
  "home used of each model each day, which homes you have and a computer's " +
  "name, when a routine next starts a home, and the size and time of each " +
  "sealed record. A wallet you connect to pay is kept where they can use " +
  "it, to renew your plan.";

export const COMPUTER =
  "A computer you added runs lexe.bot on your own machine. It is not a " +
  "confidential VM, and nothing on this page vouches for it: it is as " +
  "private as that machine is. Its key stays on it.";

export const CHECK_YOURSELF =
  "lexe.cloud publishes every release it runs, and how to rebuild one from " +
  "source. You don't have to take this app's word.";

/** The verified line's words while the cloud home's host failed a check. */
export const HOST_FAILED = "The host failed a check";

/**
 * Whether the verified line shows for the cloud home's last `check`: not
 * before any check, nor after only a development build's pass, which proves
 * nothing. A failure after the last pass shows over it.
 */
export function verifiedShown(check: HostCheckView): boolean {
  return !!check.failed || !!check.passed?.proof;
}

/**
 * The cloud home's last check, from `settings`, for the verified line of a
 * chat on `home` or of its row: none for a computer, or where the line says
 * nothing.
 */
export function verifiedCheck(
  settings: SettingsView | null,
  home: HomeView | undefined,
): HostCheckView | null {
  const check = settings?.verification.cloud_home;
  if (home?.kind !== "cloud" || !check) return null;
  return verifiedShown(check) ? check : null;
}

/**
 * What the verified line says of `check`, which it shows: that the host
 * failed, or by whom, unless `short`, and when it was verified. Only a pass
 * reads the time, from `now`, so that a failure ticks no clock.
 */
export function verifiedText(
  check: HostCheckView,
  now: () => number,
  short = false,
): string {
  const { passed } = check;
  if (check.failed || !passed) return HOST_FAILED;
  const by = short ? "Verified" : "Verified by your browser";
  return `${by} ${whenAgo(passed.at, now())}`;
}

/** A host's last check, in the lines the page shows. */
export interface HostLines {
  /** The check that failed after the last good one, if any. */
  failed: string | null;
  /** When the last good check was made, or that none was. */
  checked: string | null;
  /** What the last good check proved. */
  facts: Fact[];
}

/**
 * A fact that a check proved, with the measurements it vouches for, and a
 * link to where it can be compared.
 */
export interface Fact {
  text: string;
  measurements: MeasurementView[] | null;
  link: Link | null;
}

/** A link out, to lexe.cloud's own pages or to Tinfoil's release. */
export interface Link {
  label: string;
  href: string;
}

/** What the cloud home last reported of its checkers, in the page's lines. */
export interface ModelsLines {
  /** When the cloud home reported, or that it hasn't yet. */
  reported: string;
  services: ServiceLines[];
}

/** What a service's checker last verified, as the cloud home reported it. */
export interface ServiceLines {
  heading: string;
  /** Its state, unless it verified; a warning if it failed. */
  state: { text: string; warning: boolean } | null;
  /** What it verified, if it did. */
  facts: Fact[];
}

/**
 * The lines of `check`; `unchecked` is what they say before any check.
 */
export function hostLines(
  check: HostCheckView,
  unchecked: string,
  now = Date.now(),
): HostLines {
  const at = (ms: number) => dayAndTime(ms, { now });
  const failed =
    check.failed &&
    `The last check, on ${at(check.failed.at)}, failed: ` +
      `${sentence(check.failed.error)} This device has given that host ` +
      "nothing since.";
  const { passed } = check;
  if (!passed) return { failed, checked: failed ? null : unchecked, facts: [] };
  return {
    failed,
    checked: `Checked by this device on ${at(passed.at)}.`,
    facts: passed.proof ? proofFacts(passed.proof) : [DEV_HOST],
  };
}

/**
 * The lines of the cloud home's last report of its checkers, if it has
 * reported.
 */
export function modelsLines(
  verification: VerificationView,
  now = Date.now(),
): ModelsLines {
  const { enclaves } = verification;
  if (!enclaves) {
    return { reported: unreported(verification.enclaves_since), services: [] };
  }
  const at = (ms: number) => dayAndTime(ms, { now });
  const { models, search } = enclaves;
  return {
    reported: `Reported by your cloud home on ${at(enclaves.at)}.`,
    services: [
      serviceLines("Models", models, MODELS_FAILED, at),
      ...(search
        ? [serviceLines("Web search", search, SEARCH_FAILED, at)]
        : []),
    ],
  };
}

/** What the page says until the cloud home reports, from release `since`. */
export function unreported(since: string): string {
  return (
    "Your cloud home hasn't reported its checker to this device yet. It " +
    `does when this device connects to it, from lexe.cloud release ${since} ` +
    "on."
  );
}

/**
 * The links out: lexe.cloud's pages, and the cloud home's release, if it is
 * an `https` address that this UI's rule for a page's link accepts too.
 */
export function links(verification: VerificationView): Link[] {
  const release = httpsUrl(
    verification.cloud_home.passed?.proof?.release?.link,
  );
  return [
    { label: "Verify a host", href: verification.verify_url },
    { label: "The release log", href: verification.log_url },
    ...(release ? [{ label: "Rebuild this release", href: release }] : []),
  ];
}

/** That the key service's host has been one since it started. */
const KEY_HOST_ROLE = fact(
  "It is a key host and has run no cloud home since it started: its virtual " +
    "TPM records that, and the hardware report covers the record.",
);

/** A development build's check, whose hosts' evidence is fake. */
const DEV_HOST = fact(
  "This build trusts any host: it is a development build, and its hosts' " +
    "reports are fake.",
);

/** That a cloud home's checker of the models failed, or may have. */
const MODELS_FAILED =
  "Your cloud home has no report from its checker. If the checker has " +
  "failed, turns fail until it recovers: nothing goes to a model unchecked.";

/** That a cloud home's checker of web search failed, or may have. */
const SEARCH_FAILED =
  "Your cloud home has no report from its checker. If the checker has " +
  "failed, searches fail until it recovers: nothing goes to the search " +
  "server unchecked.";

/** What a service's checker last verified; `failed` says it failed. */
function serviceLines(
  heading: string,
  check: EnclaveCheckView,
  failed: string,
  at: (ms: number) => string,
): ServiceLines {
  const state = (text: string, warning = false) => ({
    heading,
    state: { text, warning },
    facts: [],
  });
  switch (check.state) {
    case "verified":
      return { heading, state: null, facts: reportFacts(check.report, at) };
    case "checking":
      return state("Its checker is verifying Tinfoil's enclave.");
    case "failed":
      return state(failed, true);
    case "direct":
      return state(
        "Your cloud home sends to its provider directly, with no checker.",
      );
    case "unknown":
      return state(
        "Your cloud home reported something this app doesn't know yet. " +
          "Update the app.",
      );
  }
}

/** What a checker verified of an enclave, its measurements last. */
function reportFacts(
  report: EnclaveReportView,
  at: (ms: number) => string,
): Fact[] {
  const verified = at(report.verified_at);
  const release = report.release ? `, release ${report.release}` : "";
  const href = httpsUrl(report.release_link);
  return [
    fact(
      `Its checker (${report.proxy}) verified Tinfoil's enclave at ` +
        `${report.host}, on ${verified}.`,
    ),
    {
      ...fact(
        `The enclave runs Tinfoil's published code: ${report.repo}${release}.`,
      ),
      link: href ? { label: "Tinfoil's release", href } : null,
    },
    {
      ...fact("Requests are sealed to that enclave's key."),
      measurements: report.measurements,
    },
  ];
}

/** `link`, if it is an `https` address this UI's rule for a link accepts. */
function httpsUrl(link: string | null | undefined): string | null {
  const href = pageUrl(link);
  return href?.startsWith("https:") ? href : null;
}

/** What `proof` proved, in the order a person would check it. */
function proofFacts(proof: ProofView): Fact[] {
  const signed = proof.vtpm
    ? "its hardware report is signed by Intel, and its virtual TPM by " +
      "Microsoft."
    : "its hardware report is signed by Intel.";
  const { release } = proof;
  const runs = release
    ? [
        fact(
          `It runs lexe.cloud release ${proof.version} of ${release.date}, ` +
            `built from public source at ${release.revision}.`,
        ),
        fact(
          "That release is in lexe.cloud's public release log, and " +
            "lexe.cloud sent no revocation of it.",
        ),
        {
          ...fact("Its measurements are that release's."),
          measurements: proof.measurements,
        },
      ]
    : [fact("This build trusts any release: it is a development build.")];
  return [
    fact(`The host is a confidential VM: ${signed}`),
    fact(
      "The connection ends inside that VM: its key is part of the hardware " +
        "report.",
    ),
    ...(proof.key_host_role ? [KEY_HOST_ROLE] : []),
    ...runs,
    fact(tcbLine(proof.tcb)),
  ];
}

function tcbLine(tcb: TcbView): string {
  switch (tcb.kind) {
    case "up_to_date":
      return "Intel lists its firmware as up to date.";
    case "advisories": {
      const ids = tcb.ids.length ? `: ${listed(tcb.ids)}` : "";
      return (
        "Intel lists advisories for its firmware level, which lexe.cloud " +
        `accepts${ids}.`
      );
    }
  }
}

function fact(text: string): Fact {
  return { text, measurements: null, link: null };
}
