/**
 * `/verify`'s check of one host: its report, from the route, verified by
 * the wasm verifier as a desktop's host is, and the checklist the page
 * shows for it. Each row comes from what the verifier returned or threw,
 * or from what the route sent that the verifier accepted; no row passes
 * that the verifier did not check.
 */

import { ApiError, ErrorCode, errorMessage } from "../api";
import type { RelayedAttestation, TrustPolicy } from "../desktop/api";
import {
  newNonce,
  type Verified,
  VerifierLoadError,
  verifyAttestation,
} from "../desktop/desktop";
import { trustPolicy } from "../desktop/policy";
import type { ImageRelease } from "../transparency/api";
import { SOURCE_URL } from "../transparency/source";
import { getReport, type HostKind } from "./api";

/** What checking a host came to. */
export type Outcome =
  /** Asking for its report, or checking it. */
  | { state: "checking" }
  /**
   * Nothing was checked: no host was ready, the route refused, or the
   * verifier didn't load. `error` says why.
   */
  | { state: "unchecked"; error: string }
  /** The verifier ran on the report the host made for `nonce`. */
  | {
      state: "checked";
      nonce: string;
      relayed: RelayedAttestation;
      result: CheckResult;
    };

/** What the verifier proved, by `policy`, or why it rejected the host. */
export type CheckResult =
  | { ok: true; host: Verified; policy: TrustPolicy }
  | { ok: false; error: string };

/**
 * Asks for the report of a host of kind `kind` for a fresh nonce, and
 * verifies it by the site's built-in log, the keys' host as a KMS host.
 * Without this browser's floor, and raising none: checking a host on a newer
 * release here must not fail one on an older, as the key host may be, nor
 * change what the user's own desktop's check accepts.
 */
export async function checkHost(kind: HostKind): Promise<Outcome> {
  const nonce = newNonce();
  let relayed: RelayedAttestation;
  try {
    relayed = await getReport(kind, nonce);
  } catch (e) {
    return { state: "unchecked", error: unansweredMessage(e) };
  }

  let result: CheckResult;
  try {
    const policy = trustPolicy(relayed.policy);
    const expect = kind === "keys" ? "kms_host" : "desktop_mode";
    const host = await verifyAttestation(relayed, nonce, policy, expect);
    result = { ok: true, host, policy };
  } catch (e) {
    if (e instanceof VerifierLoadError) {
      const error =
        "Your browser couldn't load the checker. Check your connection and try again.";
      return { state: "unchecked", error };
    }
    result = { ok: false, error: errorMessage(e) };
  }
  return { state: "checked", nonce, relayed, result };
}

/** Why the route gave no report, in this page's words. */
export function unansweredMessage(e: unknown): string {
  if (!(e instanceof ApiError)) return errorMessage(e);
  // The route's own words say how long to wait, and which release the log
  // lacks.
  if (e.status === 429 || e.code === ErrorCode.UnknownRelease) {
    return e.msg ?? e.message;
  }
  if (e.code === ErrorCode.HostUnreachable) {
    return "The host didn't answer. Try again in a moment.";
  }
  return e.message;
}

// --- The checklist --- //

export type RowId =
  | "fresh"
  | "hardware"
  | "cloud"
  | "release"
  | "source"
  | "key"
  | "role"
  | "mode";

/** Never `pass` for a check the verifier did not make. */
export type Mark = "pass" | "fail" | "pending" | "unchecked";

export interface Row {
  id: RowId;
  title: string;
  mark: Mark;
  /** What the check shows, or for a failure the verifier's reason, whole. */
  detail: string | null;
  /** The values behind it, in monospace. */
  evidence: Evidence[];
  link: { href: string; text: string } | null;
}

export interface Evidence {
  label: string;
  value: string;
}

const TITLES: Record<RowId, string> = {
  fresh: "Fresh",
  hardware: "Genuine Intel TDX hardware",
  cloud: "In Microsoft Azure",
  release: "Runs a published release",
  source: "Built from this source",
  key: "Its key is in the report",
  role: "Keeps keys, runs no desktops",
  mode: "Desktop mode on this boot",
};

const ROW_IDS = Object.keys(TITLES) as RowId[];

/** Each host has its own role check. */
function rowIds(kind: HostKind): RowId[] {
  return ROW_IDS.filter((id) => id !== (kind === "keys" ? "mode" : "role"));
}

/**
 * The row each of the verifier's reasons belongs to, by how the reason
 * begins (`VerifyError`, `LogError` and the wasm's `Error` in
 * `public/lexe-cloud`, and `trustPolicy`'s). Earlier rows' are matched
 * first. A reason not here shows at the card's top.
 */
const FAILURES: [RowId, string[]][] = [
  [
    "fresh",
    [
      "Unsupported attestation document version",
      "Nonce is not the challenge",
      "Malformed nonce",
      "TD quote REPORT_DATA does not bind",
      "TPM quote extra data does not bind",
    ],
  ],
  [
    "hardware",
    [
      "TD quote ",
      "No collateral for the TD quote",
      "Malformed collateral",
      "HCL ",
    ],
  ],
  ["cloud", ["No AK certificate chain", "AK certificate"]],
  [
    "release",
    [
      "Release proof rejected",
      "Untrusted host",
      // The quote over the PCRs and its signature by the AK.
      "TPM quote ",
      "PCR values ",
      "The control plane vouched for the host by another release log",
    ],
  ],
  ["key", ["TLS certificate is not the one", "Malformed certificate"]],
  [
    "mode",
    [
      "Conflicting desktop release identity",
      "Desktop admission requires",
      "The quote does not prove desktop mode",
    ],
  ],
  ["role", ["Not a KMS host", "Evidence does not cover the role register"]],
];

/** The row the verifier's reason `error` belongs to, if any. */
export function failedRow(error: string): RowId | null {
  const row = FAILURES.find(([, starts]) =>
    starts.some((start) => error.startsWith(start)),
  );
  return row?.[0] ?? null;
}

/**
 * The checklist of a host of kind `kind`, `sourceUrl` where the source is
 * published.
 */
export function rows(
  kind: HostKind,
  outcome: Outcome,
  sourceUrl: string | null = SOURCE_URL,
): Row[] {
  const ids = rowIds(kind);
  const marked = (mark: Mark) => ids.map((id) => row(id, mark));
  if (outcome.state === "checking") return marked("pending");
  if (outcome.state === "unchecked") return marked("unchecked");

  // The verifier stops at the first failure, so it checked nothing else to
  // the end.
  const { result } = outcome;
  if (!result.ok) {
    const failed = failedRow(result.error);
    return ids.map((id) =>
      id === failed
        ? { ...row(id, "fail"), detail: result.error }
        : row(id, "unchecked"),
    );
  }
  // Fake evidence: the verifier checks only that it answers the nonce,
  // which nothing signed.
  if (result.policy.kind !== "log") return marked("unchecked");
  const list = passed(outcome.nonce, result.host, result.policy, sourceUrl);
  list.push(kind === "keys" ? roleRow() : modeRow(result.host));
  return list;
}

/** A row with no detail, evidence or link. */
function row(id: RowId, mark: Mark): Row {
  return {
    id,
    title: TITLES[id],
    mark,
    detail: null,
    evidence: [],
    link: null,
  };
}

/** The rows of a host the verifier accepted by the release log. */
function passed(
  nonce: string,
  host: Verified,
  policy: Extract<TrustPolicy, { kind: "log" }>,
  sourceUrl: string | null,
): Row[] {
  // From `check_binding` and the signed quote that carries the nonce.
  const fresh: Row = {
    ...row("fresh", "pass"),
    detail:
      "It answered the random number this page made just now, so the report is not a replay.",
    evidence: [{ label: "Nonce", value: nonce }],
  };

  // The TD quote, verified against Intel's root with the collateral, and
  // its TCB status, which the verifier accepts only if it is `UpToDate` or
  // `SWHardeningNeeded`.
  const tcb = host.tcb_status ?? "";
  const hardware: Row = {
    ...row("hardware", "pass"),
    detail: `Intel's root key signs the keys behind the report. ${tcbWords(tcb)}`,
    evidence: [{ label: "TCB status", value: tcb }],
  };

  // `proof_of_cloud`: on Azure, the AK certificate's chain to Microsoft's
  // vTPM root, for a confidential VM. A TD booted directly has none.
  const cloud: Row = host.proof_of_cloud
    ? {
        ...row("cloud", "pass"),
        detail:
          "Microsoft certifies the key of its virtual TPM, which signed the report, as an Azure confidential VM's.",
        evidence: [{ label: "Proof", value: host.proof_of_cloud }],
      }
    : {
        ...row("cloud", "unchecked"),
        detail: "The report doesn't show which cloud the host runs in.",
      };

  // The release the log proved, by the policy's keys and witness threshold
  // and the revocations sent, whose image's measurements the live ones
  // equal. The entry's place in the log is the proof's, which the verifier
  // checked.
  const { image } = host;
  const { proof, revocations } = policy;
  const threshold = policy.policy.witness_threshold;
  const witnesses =
    typeof threshold === "number" && threshold > 0
      ? `At least ${threshold} independent witnesses cosigned the log.`
      : "This log needs no witnesses to cosign it yet.";
  const revoked =
    revocations.length === 0
      ? "No revocations came with the report."
      : "None of the revocations that came with the report names it.";
  const entry = logEntry(proof);
  const release: Row = {
    ...row("release", "pass"),
    detail: `It booted exactly the image of release ${host.release}${image?.debug ? ", a debug image," : ""} that Lexe signed into the public log. ${witnesses} ${revoked}`,
    evidence: [
      { label: "Release", value: host.release },
      ...(image ? [{ label: "Image", value: image.image_id }] : []),
      ...(image ? measured(host, image) : []),
      ...(entry ? [{ label: "Log entry", value: entry }] : []),
      { label: "Witnesses needed", value: String(threshold ?? 0) },
      { label: "Revocations sent", value: String(revocations.length) },
    ],
    link: { href: "/transparency", text: "The release log" },
  };

  // The log entry's commit, which Lexe's release key signed. The verifier
  // does not check what the image was built from: a rebuild does.
  const source: Row = {
    ...row("source", "unchecked"),
    detail: sourceUrl
      ? "The log entry Lexe signed says the image was built from this commit. Only a rebuild checks that: see “Rebuild it yourself”, below."
      : "The log entry Lexe signed says the image was built from this commit. The source is not published yet.",
    evidence: image ? [{ label: "Commit", value: image.revision }] : [],
    link:
      sourceUrl && image
        ? { href: `${sourceUrl}/commit/${image.revision}`, text: "The commit" }
        : null,
  };

  // `cert_key`: the key of the certificate the relay saw, whose hash the
  // verifier found in the report.
  const key: Row = {
    ...row("key", "pass"),
    detail:
      "The report binds the key of the certificate the host's server presented to lexe.cloud's relay. Browsers trust that key with a desktop's secrets only after a check like this one.",
    evidence: [{ label: "Key", value: host.cert_key }],
  };

  return [fresh, hardware, cloud, release, source, key];
}

/**
 * The keys' host's role, which the verifier checked: its TPM records that
 * it keeps keys.
 */
function roleRow(): Row {
  return {
    ...row("role", "pass"),
    detail:
      "Its TPM, which signed the report, records that since it started the host has kept keys and run no desktop. Only a restart clears that record, and a restart also clears the keys.",
  };
}

/** This public report can prove mode only, even on an occupied host. */
function modeRow(host: Verified): Row {
  if (host.admission !== "mode") {
    return {
      ...row("mode", "unchecked"),
      detail: "This release has no verified desktop mode.",
    };
  }
  return {
    ...row("mode", "pass"),
    detail:
      "The host is in desktop mode for this boot. This check says nothing about who can use it or whether it is free.",
  };
}

/** Intel's TCB status, as the verifier accepts it, in plain words. */
export function tcbWords(status: string): string {
  switch (status) {
    case "UpToDate":
      return "Intel rates its firmware and microcode up to date.";
    case "SWHardeningNeeded":
      return "Intel rates its firmware and microcode up to date, and advises that software on it guard against known processor issues.";
  }
  return `Intel rates it ${status}.`;
}

/** What the host measured beside what the logged release predicts. */
function measured(host: Verified, image: ImageRelease): Evidence[] {
  const live: Record<string, string | undefined> = host.measurements ?? {};
  const registers: [string, string | undefined, string][] = [];
  if (image.azure_cvm) {
    for (const pcr of ["pcr4", "pcr9", "pcr11"] as const) {
      const name = `PCR ${pcr.slice(3)}`;
      registers.push([name, live[pcr], image.azure_cvm[pcr]]);
    }
  } else if (image.tdx) {
    for (const reg of ["mrtd", "rtmr0", "rtmr1", "rtmr2", "rtmr3"] as const) {
      const name = reg === "mrtd" ? "MRTD" : `RTMR ${reg.slice(4)}`;
      registers.push([name, live[reg], image.tdx[reg]]);
    }
  }
  return registers.flatMap(([name, value, logged]) => [
    { label: `${name}, measured`, value: value ?? "" },
    { label: `${name}, in the log`, value: logged },
  ]);
}

/**
 * The entry's place in the log, from a `ReleaseProof`: its index and the
 * size of the checkpoint's tree, the note's second line.
 */
function logEntry(proof: unknown): string | null {
  const { proof: inclusion, checkpoint } = (proof ?? {}) as {
    proof?: { leaf_index?: number };
    checkpoint?: string;
  };
  const index = inclusion?.leaf_index;
  const size = checkpoint?.split("\n")[1];
  if (index === undefined || !size) return null;
  return `${index}, in a checkpoint of ${size}`;
}

// --- The verdict --- //

export type Verdict =
  | "checking"
  | "unchecked"
  | "trusted"
  | "untrusted"
  | "fake";

export function verdict(outcome: Outcome): Verdict {
  if (outcome.state !== "checked") return outcome.state;
  const { result } = outcome;
  if (!result.ok) return "untrusted";
  return result.policy.kind === "log" ? "trusted" : "fake";
}

/** What several hosts' checks come to: `partial` where some hosts were
 * trusted and the rest couldn't be checked. */
export type Overall = Verdict | "partial";

/**
 * What `outcomes` come to together: checking until every check ends, then
 * trusted only if every host is, else untrusted if any host is, else fake if
 * any evidence is.
 */
export function overall(outcomes: Outcome[]): Overall {
  const verdicts = outcomes.map(verdict);
  if (verdicts.includes("checking")) return "checking";
  if (verdicts.every((v) => v === "trusted")) return "trusted";
  if (verdicts.includes("untrusted")) return "untrusted";
  if (verdicts.includes("fake")) return "fake";
  return verdicts.every((v) => v === "unchecked") ? "unchecked" : "partial";
}

/** What the card says at its top: why nothing was checked, or a failure no
 * row owns. */
export function cardError(outcome: Outcome): string | null {
  if (outcome.state === "unchecked") return outcome.error;
  if (outcome.state !== "checked" || outcome.result.ok) return null;
  const { error } = outcome.result;
  return failedRow(error) ? null : error;
}
