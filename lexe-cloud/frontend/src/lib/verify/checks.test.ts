import { describe, expect, it } from "vitest";
import docJson from "../../../../attest/tests/fixtures/azure-3-doc.json?raw";
import manifestJson from "../../../../attest/tests/fixtures/azure-3-manifest.json?raw";
import { ApiError, ErrorCode } from "../api";
import type { RelayedAttestation, TrustPolicy } from "../desktop/api";
import type { Verified } from "../desktop/desktop";
import {
  cardError,
  failedRow,
  type Outcome,
  overall,
  type Row,
  rows,
  unansweredMessage,
  verdict,
} from "./checks";

/** A real Azure host's report, `lexe-cloud-attest`'s fixture. */
const DOC = JSON.parse(docJson);
/** The release it booted, as the log records it. */
const { version, ...IMAGE } = JSON.parse(manifestJson);

const LOG_POLICY = {
  log_name: "staging.lexe.cloud/releases",
  log_key: "11".repeat(32),
  floor: null,
  witness_threshold: 0,
};

/** A release proof's parts the page reads: entry 7 of a tree of 8. */
const PROOF = {
  entry: "",
  proof: { leaf_index: 7, hashes: [] },
  checkpoint: "staging.lexe.cloud/releases\n8\nAAAA\n\n— staging sig\n",
};

const POLICY: TrustPolicy = {
  kind: "log",
  policy: LOG_POLICY,
  proof: PROOF,
  revocations: [],
};

const RELAYED: RelayedAttestation = {
  doc: DOC,
  tls_cert: "",
  collateral: null,
  policy: POLICY,
  newer_release: null,
};

/** What the verifier returns for the fixture's report, by its PCRs. */
const VERIFIED: Verified = {
  release: version,
  platform: "azure_cvm",
  image: IMAGE,
  measurements: {
    platform: "azure_cvm",
    pcr4: DOC.evidence.tpm_quote.pcrs["4"],
    pcr9: DOC.evidence.tpm_quote.pcrs["9"],
    pcr11: DOC.evidence.tpm_quote.pcrs["11"],
  },
  role: null,
  proof_of_cloud: "Microsoft Azure vTPM",
  tcb_status: "UpToDate",
  floor: { tree_size: 8, version },
  tls_spki: "",
  cert_key: `04${"ab".repeat(64)}`,
  vm: null,
};

function checked(
  result: Extract<Outcome, { state: "checked" }>["result"],
): Outcome {
  return { state: "checked", nonce: DOC.nonce, relayed: RELAYED, result };
}

const trusted = checked({ ok: true, host: VERIFIED, policy: POLICY });

/** Each row's mark, by its id. */
function marks(list: Row[]): Record<string, string> {
  return Object.fromEntries(list.map((row) => [row.id, row.mark]));
}

/** The row `id` of `list`. */
function find(list: Row[], id: string): Row {
  const row = list.find((r) => r.id === id);
  if (!row) throw new Error(`No row ${id}`);
  return row;
}

describe("a host's checklist", () => {
  it("passes what the verifier checked of a real Azure host", () => {
    const list = rows("desktops", trusted, null);
    expect(marks(list)).toEqual({
      fresh: "pass",
      hardware: "pass",
      cloud: "pass",
      release: "pass",
      // The log says so; only a rebuild checks it.
      source: "unchecked",
      key: "pass",
      mode: "unchecked",
    });
    expect(verdict(trusted)).toBe("trusted");
    expect(cardError(trusted)).toBeNull();

    expect(find(list, "fresh").evidence).toEqual([
      { label: "Nonce", value: DOC.nonce },
    ]);
    const hardware = find(list, "hardware");
    expect(hardware.evidence).toEqual([
      { label: "TCB status", value: "UpToDate" },
    ]);
    expect(hardware.detail).toContain("up to date");
  });

  it("passes only verified desktop mode and never a reservation", () => {
    const host = { ...VERIFIED, admission: "mode" as const };
    const result = checked({ ok: true, host, policy: POLICY });
    expect(find(rows("desktops", result), "mode").mark).toBe("pass");
    expect(marks(rows("keys", result))).not.toHaveProperty("mode");
    const fake = checked({ ok: true, host, policy: { kind: "fake" } });
    expect(find(rows("desktops", fake), "mode").mark).toBe("unchecked");
    const error = "The quote does not prove desktop mode";
    const failure = checked({ ok: false, error });
    expect(find(rows("desktops", failure), "mode").mark).toBe("fail");
    expect(verdict(failure)).toBe("untrusted");
  });

  it("shows each PCR the host measured beside the release's", () => {
    const release = find(rows("desktops", trusted, null), "release");
    const value = (label: string) =>
      release.evidence.find((e) => e.label === label)?.value;
    for (const pcr of ["4", "9", "11"]) {
      const live = DOC.evidence.tpm_quote.pcrs[pcr];
      expect(value(`PCR ${pcr}, measured`)).toBe(live);
      expect(value(`PCR ${pcr}, in the log`)).toBe(
        IMAGE.azure_cvm[`pcr${pcr}`],
      );
      expect(live).toBe(IMAGE.azure_cvm[`pcr${pcr}`]);
    }
    expect(value("Release")).toBe("0.1.0");
    expect(value("Image")).toBe(IMAGE.image_id);
    expect(value("Log entry")).toBe("7, in a checkpoint of 8");
    expect(value("Witnesses needed")).toBe("0");
    expect(value("Revocations sent")).toBe("0");
    expect(release.detail).toContain("needs no witnesses");
    expect(release.link?.href).toBe("/transparency");
  });

  it("links the source commit only once the source is published", () => {
    const unpublished = find(rows("desktops", trusted, null), "source");
    expect(unpublished.evidence).toEqual([{ label: "Commit", value: "dirty" }]);
    expect(unpublished.detail).toContain("The source is not published yet.");
    expect(unpublished.link).toBeNull();

    const url = "https://example.com/source";
    const published = find(rows("desktops", trusted, url), "source");
    expect(published.link?.href).toBe(`${url}/commit/dirty`);
  });

  it("says when the report shows no cloud", () => {
    const tdx = { ...VERIFIED, platform: "tdx" as const, proof_of_cloud: null };
    const outcome = checked({ ok: true, host: tdx, policy: POLICY });
    const cloud = find(rows("desktops", outcome, null), "cloud");
    expect(cloud.mark).toBe("unchecked");
    expect(cloud.detail).toContain("doesn't show which cloud");
  });

  it("checks nothing of fake evidence", () => {
    const fake = checked({
      ok: true,
      host: { ...VERIFIED, platform: null, image: null, measurements: null },
      policy: { kind: "fake" },
    });
    expect(new Set(Object.values(marks(rows("desktops", fake, null))))).toEqual(
      new Set(["unchecked"]),
    );
    expect(verdict(fake)).toBe("fake");
  });

  it("is pending while checking, and unchecked without a report", () => {
    const checking: Outcome = { state: "checking" };
    expect(new Set(Object.values(marks(rows("desktops", checking))))).toEqual(
      new Set(["pending"]),
    );
    expect(verdict(checking)).toBe("checking");

    const error = "No host is ready to check right now. Try again in a minute.";
    const unchecked: Outcome = { state: "unchecked", error };
    expect(new Set(Object.values(marks(rows("desktops", unchecked))))).toEqual(
      new Set(["unchecked"]),
    );
    expect(cardError(unchecked)).toBe(error);
  });
});

describe("the keys' host's role", () => {
  const kms = { ...VERIFIED, role: { role: "kms" as const } };

  it("passes once its TPM records that it keeps keys", () => {
    const outcome = checked({ ok: true, host: kms, policy: POLICY });
    const list = rows("keys", outcome, null);
    expect(marks(list).role).toBe("pass");
    expect(find(list, "role").detail).toContain("run no desktop");
    expect(verdict(outcome)).toBe("trusted");
  });

  it("fails when the report doesn't show it", () => {
    const error =
      "Evidence does not cover the role register, as a KMS host's must";
    const outcome = checked({ ok: false, error });
    const role = find(rows("keys", outcome, null), "role");
    expect(role.mark).toBe("fail");
    expect(role.detail).toBe(error);
    expect(verdict(outcome)).toBe("untrusted");
  });

  it("is no row of a host that runs desktops", () => {
    const outcome = checked({ ok: true, host: kms, policy: POLICY });
    const ids = rows("desktops", outcome, null).map((row) => row.id);
    expect(ids).not.toContain("role");
    const pending = rows("desktops", { state: "checking" });
    expect(pending.map((row) => row.id)).not.toContain("role");
  });

  it("says it plainly", () => {
    const outcome = checked({ ok: true, host: kms, policy: POLICY });
    const role = find(rows("keys", outcome, null), "role");
    const text = `${role.title} ${role.detail}`.toLowerCase();
    for (const word of ["attest", "tenant", "provision"]) {
      expect(text).not.toContain(word);
    }
  });
});

describe("a failed check", () => {
  /** The verifier's own reasons, and the row each belongs to. */
  const REASONS: [string, string | null][] = [
    ["Nonce is not the challenge", "fresh"],
    [
      "TPM quote extra data does not bind the nonce and TLS certificate",
      "fresh",
    ],
    ["TD quote TCB status OutOfDate is not acceptable", "hardware"],
    ["No collateral for the TD quote", "hardware"],
    ["HCL report's TD report is not the TD quote's", "hardware"],
    ["AK certificate chain is not valid at this time", "cloud"],
    ["No AK certificate chain, so no proof of cloud", "cloud"],
    ["TPM quote signature does not verify with the AK", "release"],
    [
      "Release proof rejected: Image is revoked: Built from the wrong commit",
      "release",
    ],
    [
      "Untrusted host: Live measurements differ from the release's prediction",
      "release",
    ],
    [
      "The control plane vouched for the host by another release log than this site trusts.",
      "release",
    ],
    ["TLS certificate is not the one the host presented", "key"],
    ["Malformed certificate: not DER", "key"],
    ["Not a KMS host: its TPM records a host that runs desktops", "role"],
    ["Evidence does not cover the role register, as a KMS host's must", "role"],
    ["Malformed attestation document: missing field `nonce`", null],
  ];

  it("fails the row its reason belongs to, and checks no other", () => {
    for (const [error, id] of REASONS) {
      expect(failedRow(error), error).toBe(id);
      const outcome = checked({ ok: false, error });
      expect(verdict(outcome)).toBe("untrusted");
      // The keys' host, which has every row.
      const list = rows("keys", outcome, null);
      for (const row of list) {
        const failed = row.id === id;
        expect(row.mark, `${error}: ${row.id}`).toBe(
          failed ? "fail" : "unchecked",
        );
        // The reason, whole, in its row, else at the card's top.
        expect(row.detail).toBe(failed ? error : null);
      }
      expect(cardError(outcome)).toBe(id ? null : error);
    }
  });
});

describe("a host that gave no report", () => {
  it("says why in the page's words, or the route's where they say more", () => {
    const noHost = new ApiError(503, ErrorCode.NoHostReady, "Ignored");
    expect(unansweredMessage(noHost)).toBe(
      "No host is ready to check right now. Try again in a minute.",
    );
    const wait =
      "Many people are checking hosts right now. Try again in 1 second.";
    expect(
      unansweredMessage(new ApiError(429, ErrorCode.RateLimited, wait)),
    ).toBe(wait);
    const unknown =
      "The host runs release 0.3.0, which is not in the release log";
    expect(
      unansweredMessage(new ApiError(502, ErrorCode.UnknownRelease, unknown)),
    ).toBe(unknown);
    expect(
      unansweredMessage(
        new ApiError(502, ErrorCode.HostUnreachable, "Ignored"),
      ),
    ).toBe("The host didn't answer. Try again in a moment.");
    expect(unansweredMessage(new Error("Couldn't reach the server."))).toBe(
      "Couldn't reach the server.",
    );
  });
});

describe("the hosts' checks together", () => {
  const checking: Outcome = { state: "checking" };
  const unchecked: Outcome = { state: "unchecked", error: "No host" };
  const untrusted = checked({ ok: false, error: "Nonce is not the challenge" });
  const fake = checked({ ok: true, host: VERIFIED, policy: { kind: "fake" } });

  it("is checking until every check ends", () => {
    expect(overall([checking, trusted])).toBe("checking");
    expect(overall([untrusted, checking])).toBe("checking");
  });

  it("is trusted only if every host is", () => {
    expect(overall([trusted, trusted])).toBe("trusted");
    expect(overall([trusted, unchecked])).toBe("partial");
    expect(overall([unchecked, unchecked])).toBe("unchecked");
  });

  it("is untrusted if any host is, else fake if any evidence is", () => {
    expect(overall([trusted, untrusted])).toBe("untrusted");
    expect(overall([fake, untrusted])).toBe("untrusted");
    expect(overall([fake, fake])).toBe("fake");
    expect(overall([unchecked, fake])).toBe("fake");
  });
});
