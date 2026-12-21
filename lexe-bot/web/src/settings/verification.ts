/**
 * Settings' "Verification": what this device checked of the hosts that the
 * cloud home's key goes to, and what the cloud home last reported of the
 * checkers that verify Tinfoil's enclaves. Every value it shows is one a
 * check passed, the release log this build pins, or the cloud home's report.
 */

import { tick } from "svelte";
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
import { dayAndTime, listed, sentence } from "../lib/format";
import { followLink } from "../lib/router.svelte";

export const INTRO =
  "Cloud runs on lexe.cloud inside a confidential VM, whose hardware keeps " +
  "the VM's memory and disk from whoever runs the server, Lexe included. " +
  "Before this device gives Cloud the key, it checks the VM for itself. " +
  "Below is what this device checked.";

export const CLOUD_HOME_UNCHECKED =
  "This device hasn't checked Cloud's host yet. This device checks the " +
  "host every time it wakes Cloud.";

export const KEY_SERVICE =
  "So that routines can run while your devices are off, this device gives " +
  "Cloud's key to lexe.cloud's key service. The key service runs in a " +
  "confidential VM of its own, and this device first checks that VM the " +
  "same way.";

export const KEY_HOST_UNCHECKED =
  "This device hasn't given Cloud's key to the key service, so it hasn't " +
  "checked the key service's host.";

export const MODELS =
  "What you send a model leaves Cloud only through a checker that is part " +
  "of the lexe.cloud release on Cloud's host. Before sending anything, the " +
  "checker verifies that Tinfoil's enclave runs Tinfoil's published code on " +
  "confidential hardware. Then the checker encrypts your request to that " +
  "enclave, and that enclave verifies the model's enclave before passing " +
  "your request on. Inside those enclaves your prompt is in the clear, and " +
  "nobody outside the enclaves sees your prompt. This device checked " +
  "Cloud's host but doesn't check Tinfoil's enclave itself, so it shows " +
  "what Cloud last reported.";

export const SERVERS =
  "Lexe's servers keep your chats, settings, routines and your agent's " +
  "memory only sealed, under a key that only your devices and your homes " +
  "hold. What Lexe's servers can read is what running your account takes: " +
  "the account's number and email address, your plan, payments and credit, " +
  "how many tokens each home used of each model each day, which homes you " +
  "have and a computer's name, when a routine next starts a home, and the " +
  "size and time of each sealed record. A wallet you connect to pay is " +
  "kept where Lexe's servers can use the wallet to renew your plan.";

export const COMPUTER =
  "A computer you added runs lexe.bot outside any confidential VM. Nothing " +
  "on this page checks that computer, so lexe.bot on that computer is as " +
  "private as that computer is. The computer's key stays on the computer.";

export const CHECK_YOURSELF =
  "lexe.cloud publishes every release it runs, and how to rebuild each " +
  "release from source, so you can check what this app shows.";

/** What a home's row and its chats say while Cloud's host failed a check. */
export const HOST_FAILED = "Cloud's server failed a check";

/**
 * Whether `home` is the cloud home and its host failed this device's last
 * check, as `settings` have it. A pass is the common state, so nothing
 * outside Settings says it.
 */
export function hostFailed(
  settings: SettingsView | null,
  home: HomeView | undefined,
): boolean {
  return home?.kind === "cloud" && !!settings?.verification.cloud_home?.failed;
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

/** A checker's report of a service, unless the checker verified it. */
type Unverified = Exclude<EnclaveCheckView, { state: "verified" }>;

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
    `The last check, on ${at(check.failed.at)}, failed. Reason: ` +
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
    reported: `Reported by Cloud on ${at(enclaves.at)}.`,
    services: [
      serviceLines("Models", models, modelsFailed("Cloud"), at),
      ...(search
        ? [serviceLines("Web search", search, SEARCH_FAILED, at)]
        : []),
    ],
  };
}

/** What the page says until the cloud home reports, from release `since`. */
export function unreported(since: string): string {
  return (
    "Cloud hasn't reported its checker to this device yet. From lexe.cloud " +
    `release ${since} on, Cloud reports its checker when this device ` +
    "connects to Cloud."
  );
}

/** What `name`'s checker of the models reports, in this page's words. */
export function modelsState(check: Unverified, name: string): string {
  return checkState(check, modelsFailed(name), name);
}

/**
 * Follows a link to Settings, calling `onfollow`, and brings Settings'
 * Verification to the top of the page, as its nav does. A focus alone would
 * scroll only its heading into view.
 */
export async function openVerification(
  e: MouseEvent,
  onfollow?: () => void,
): Promise<void> {
  if (!followLink(e, "/settings")) return;
  onfollow?.();
  await tick();
  const heading = document.getElementById("verification-title");
  heading?.closest("section")?.scrollIntoView();
  heading?.focus({ preventScroll: true });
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
  "The host's virtual TPM records that the host is a key host and has " +
    "run no cloud home since it started, and the hardware report covers " +
    "that record.",
);

/** A development build's check, whose hosts' evidence is fake. */
const DEV_HOST = fact(
  "This development build's hosts send fake reports, so the build " +
    "trusts any host.",
);

/** That `name`'s checker of the models failed, or may have. */
function modelsFailed(name: string): string {
  return (
    `${name} has no report from its checker. Nothing goes to a model ` +
    "unchecked, so if the checker has failed, the agent can't answer until " +
    "the checker recovers."
  );
}

/** That a cloud home's checker of web search failed, or may have. */
const SEARCH_FAILED =
  "Cloud has no report from its checker. Nothing goes to the search server " +
  "unchecked, so if the checker has failed, searches fail until the " +
  "checker recovers.";

/** What a service's checker last verified; `failed` says it failed. */
function serviceLines(
  heading: string,
  check: EnclaveCheckView,
  failed: string,
  at: (ms: number) => string,
): ServiceLines {
  if (check.state === "verified") {
    return { heading, state: null, facts: reportFacts(check.report, at) };
  }
  const warning = check.state === "failed";
  const state = { text: checkState(check, failed), warning };
  return { heading, state, facts: [] };
}

/** What `name`'s checker reports of a service; `failed` says it failed. */
function checkState(check: Unverified, failed: string, name = "Cloud"): string {
  switch (check.state) {
    case "checking":
      return `${name}'s checker is verifying Tinfoil's enclave.`;
    case "failed":
      return failed;
    case "direct":
      return `${name} sends to the provider directly, with no checker.`;
    case "unknown":
      return (
        `${name} reported a state that this version of the app can't show. ` +
        "Update the app."
      );
  }
}

/** What a checker verified of an enclave, its measurements last. */
function reportFacts(
  report: EnclaveReportView,
  at: (ms: number) => string,
): Fact[] {
  const verified = at(report.verified_at);
  const checker = report.proxy ? ` (${report.proxy})` : "";
  const release = report.release ? `, release ${report.release}` : "";
  const href = httpsUrl(report.release_link);
  return [
    fact(
      `Cloud's checker${checker} verified Tinfoil's enclave at ` +
        `${report.host}, on ${verified}.`,
    ),
    {
      ...fact(
        `The enclave runs Tinfoil's published code: ${report.repo}${release}.`,
      ),
      link: href ? { label: "Tinfoil's release", href } : null,
    },
    {
      ...fact("Requests are encrypted to that enclave's key."),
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
    ? "Intel signed the host's hardware report, and Microsoft signed the " +
      "host's virtual TPM"
    : "Intel signed the host's hardware report";
  const { release } = proof;
  const runs = release
    ? [
        fact(
          `The host runs lexe.cloud release ${proof.version} of ` +
            `${release.date}, built from public source at ` +
            `${release.revision}.`,
        ),
        fact(
          "That release is in lexe.cloud's public release log, and " +
            "lexe.cloud sent no revocation of that release.",
        ),
        {
          ...fact("The host's measurements match that release."),
          measurements: proof.measurements,
        },
      ]
    : [fact("This development build trusts any release.")];
  return [
    fact(`${signed}, so the host is a confidential VM.`),
    fact(
      "The connection's key is part of the hardware report, so the " +
        "connection ends inside that VM.",
    ),
    ...(proof.key_host_role ? [KEY_HOST_ROLE] : []),
    ...runs,
    fact(tcbLine(proof.tcb)),
  ];
}

function tcbLine(tcb: TcbView): string {
  switch (tcb.kind) {
    case "up_to_date":
      return "Intel lists the host's firmware as up to date.";
    case "advisories": {
      const ids = tcb.ids.length ? `: ${listed(tcb.ids)}` : "";
      return (
        "Intel lists advisories for the host's firmware level, which " +
        `lexe.cloud accepts${ids}.`
      );
    }
  }
}

function fact(text: string): Fact {
  return { text, measurements: null, link: null };
}
