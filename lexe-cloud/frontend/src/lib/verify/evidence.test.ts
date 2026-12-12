import { describe, expect, it } from "vitest";
import docJson from "../../../../attest/tests/fixtures/azure-3-doc.json?raw";
import collateralJson from "../../../../attest/tests/fixtures/azure-collateral.json?raw";
import type { RelayedAttestation } from "../desktop/api";
import {
  evidence,
  fileHref,
  policyFile,
  setupCommands,
  verifyCommand,
} from "./evidence";

/** A real Azure host's report and its collateral, `lexe-cloud-attest`'s
 * fixtures. */
const DOC = JSON.parse(docJson);
const COLLATERAL = JSON.parse(collateralJson);
/** The stand-in "certificate" whose SHA-256 the fixture's report binds. */
const CERT = "lexe-cloud-attest test tls cert";

const PROOF = {
  entry: "e",
  proof: { leaf_index: 0, hashes: [] },
  checkpoint: "c",
};

const RELAYED: RelayedAttestation = {
  doc: DOC,
  tls_cert: btoa(CERT),
  collateral: COLLATERAL,
  policy: {
    kind: "log",
    policy: {
      log_name: "staging.lexe.cloud/releases",
      log_key: "",
      floor: null,
    },
    proof: PROOF,
    revocations: [],
  },
  newer_release: null,
};

describe("the evidence", () => {
  const found = evidence("desktops", DOC.nonce, RELAYED);

  it("is what the verifier took, one file per input", () => {
    expect(found).not.toBeNull();
    if (!found) return;
    const files = Object.fromEntries(
      found.files.map((f) => [f.name, JSON.parse(f.json)]),
    );
    expect(files).toEqual({
      "desktops-doc.json": DOC,
      "desktops-proof.json": PROOF,
      "desktops-revocations.json": [],
      "desktops-collateral.json": COLLATERAL,
    });
    // `--tls-cert` is the hash the report binds.
    expect(found.certSha256).toBe(DOC.tls_cert);
    expect(found.nonce).toBe(DOC.nonce);
  });

  it("saves each file as it is", () => {
    const file = found?.files[0];
    if (!file) throw new Error("No file");
    const href = fileHref(file);
    const prefix = "data:application/json;charset=utf-8,";
    expect(href.startsWith(prefix)).toBe(true);
    expect(decodeURIComponent(href.slice(prefix.length))).toBe(file.json);
  });

  it("is checked by a command that names the nonce and certificate", () => {
    if (!found) throw new Error("No evidence");
    expect(verifyCommand(found)).toBe(
      [
        '"$attest" verify desktops-doc.json \\',
        `  --nonce ${DOC.nonce} \\`,
        `  --tls-cert ${DOC.tls_cert} \\`,
        "  --release-proof desktops-proof.json \\",
        "  --revocations desktops-revocations.json \\",
        '  --log-policy "$policy"',
      ].join("\n"),
    );
  });

  it("checks the keys' host as a KMS host", () => {
    if (!found) throw new Error("No evidence");
    const command = verifyCommand({ ...found, kind: "keys" });
    expect(command).toContain("verify keys-doc.json");
    expect(command.endsWith('--log-policy "$policy" \\\n  --kms-host')).toBe(
      true,
    );
  });

  it("is none for fake evidence", () => {
    const fake = { ...RELAYED, policy: { kind: "fake" as const } };
    expect(evidence("keys", DOC.nonce, fake)).toBeNull();
  });
});

describe("the tool and the policy", () => {
  it("come from the source, the policy of the page's environment", () => {
    expect(policyFile("prod")).toBe("prod-log-policy.json");
    expect(policyFile("staging")).toBe("staging-log-policy.json");
    // Dev builds trust staging's log.
    expect(policyFile("dev")).toBe("staging-log-policy.json");
    expect(policyFile(null)).toBe("staging-log-policy.json");

    expect(setupCommands("https://example.com/source", "prod")).toBe(
      [
        "git clone https://example.com/source source",
        "cd source",
        "cargo build --release --locked -p lexe-cloud-attest",
        "attest=$PWD/target/release/lexe-cloud-attest",
        "policy=$PWD/lexe-cloud/nix/hosts/prod-log-policy.json",
      ].join("\n"),
    );
  });
});
