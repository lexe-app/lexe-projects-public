// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type {
  HostCheckView,
  TcbView,
  VerificationView,
} from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import {
  enclaveReport,
  enclavesView,
  proof,
  verificationView,
} from "../test/verification";
import Verification from "./Verification.svelte";
import {
  CLOUD_HOME_UNCHECKED,
  COMPUTER,
  KEY_HOST_UNCHECKED,
  KEY_SERVICE,
  links,
  MODELS,
  SERVERS,
  unreported,
} from "./verification";

const now = new Date(2026, 11, 8, 12).getTime();
const at = new Date(2026, 11, 8, 9, 14).getTime();
const later = new Date(2026, 11, 8, 10, 30).getTime();
const CHECKED = "Checked by this device on Dec 8, 9:14 AM.";

const AZURE = [
  "Intel signed the host's hardware report, and Microsoft signed the host's " +
    "virtual TPM, so the host is a confidential VM.",
  "The connection's key is part of the hardware report, so the connection " +
    "ends inside that VM.",
  "The host runs lexe.cloud release 0.4.2 of 2026-12-01, built from public " +
    "source at 4f1c2a9e7b3d.",
  "That release is in lexe.cloud's public release log, and lexe.cloud sent " +
    "no revocation of that release.",
  "The host's measurements match that release.",
  "Intel lists the host's firmware as up to date.",
];

const UNREPORTED =
  "Cloud hasn't reported its checker to this device yet. From lexe.cloud " +
  "release 0.0.53 on, Cloud reports its checker when this device connects to " +
  "Cloud.";

const REPORTED = "Reported by Cloud on Dec 8, 9:14 AM.";

const VERIFIED = [
  "Cloud's checker (tinfoil-proxy 0.2.3) verified Tinfoil's enclave at " +
    "router-0.tinfoil.sh, on Dec 8, 9:02 AM.",
  "The enclave runs Tinfoil's published code: " +
    "tinfoilsh/confidential-model-router, release v0.0.183.",
  "Requests are encrypted to that enclave's key.",
];

const KEY_HOST_ROLE =
  "The host's virtual TPM records that the host is a key host and has run no " +
  "cloud home since it started, and the hardware report covers that record.";

const passed = (p = proof()): HostCheckView => ({
  passed: { at, proof: p },
  failed: null,
});

/** The page of `verification`: its paragraphs, facts and links. */
function show(verification: VerificationView) {
  const page = render(Verification, { verification, now });
  return {
    ...page,
    /** Each host's facts, the cloud home's first. */
    facts: () =>
      [...document.querySelectorAll(".facts")].map((list) =>
        [...list.querySelectorAll("li > div > span")].map((e) =>
          e.textContent?.trim(),
        ),
      ),
    links: () =>
      [...document.querySelectorAll<HTMLAnchorElement>(".links a")].map((a) => [
        a.textContent?.trim(),
        a.href,
        a.target,
      ]),
    headings: () =>
      [...document.querySelectorAll("h3")].map((e) => e.textContent?.trim()),
    /** The models block's headings, one per service. */
    services: () =>
      [...document.querySelectorAll("h4")].map((e) => e.textContent?.trim()),
    /** Each closed list's terms and values, in order. */
    details: () =>
      [...document.querySelectorAll("details dl")].map((dl) =>
        [...dl.children].map((e) => e.textContent?.trim()),
      ),
  };
}

describe("Verification", () => {
  it("says what each check does before any ran", () => {
    const page = show(verificationView());
    expect(page.lines()).toEqual([
      CLOUD_HOME_UNCHECKED,
      KEY_SERVICE,
      KEY_HOST_UNCHECKED,
      MODELS,
      UNREPORTED,
      SERVERS,
      expect.stringMatching(/^lexe.cloud publishes every release/),
    ]);
    expect(page.facts()).toEqual([]);
    expect(document.querySelector("details")).toBeNull();
    expect(page.headings()).toEqual([
      "Cloud",
      "The key service",
      "The models",
      "What Lexe's servers hold",
      "Check for yourself",
    ]);
    expect(page.services()).toEqual([]);
  });

  it("shows what a good check proved, its measurements closed", () => {
    const page = show(verificationView({ cloud_home: passed() }));
    expect(page.lines()).toContain(CHECKED);
    expect(page.facts()).toEqual([AZURE]);
    const measurements = document.querySelector("li details");
    expect(measurements?.hasAttribute("open")).toBe(false);
    expect(page.details()).toEqual([
      [
        "PCR 4",
        "4c".repeat(32),
        "PCR 9",
        "9e".repeat(32),
        "PCR 11",
        "b1".repeat(32),
      ],
    ]);
  });

  it("drops the TPM where the platform has none", () => {
    const tdx = passed(proof({ vtpm: false }));
    const page = show(verificationView({ key_host: tdx }));
    expect(page.lines()).toContain(CLOUD_HOME_UNCHECKED);
    expect(page.facts()[0]?.[0]).toBe(
      "Intel signed the host's hardware report, so the host is a " +
        "confidential VM.",
    );
  });

  it("says the key host's role after the connection, if recorded", () => {
    const role = passed(proof({ key_host_role: true }));
    const page = show(verificationView({ key_host: role }));
    expect(page.facts()).toEqual([
      [AZURE[0], AZURE[1], KEY_HOST_ROLE, ...AZURE.slice(2)],
    ]);
    page.set({ verification: verificationView({ key_host: passed() }) });
    expect(page.facts()).toEqual([AZURE]);
  });

  it("names the advisories Intel lists", () => {
    const ids = ["INTEL-SA-00837", "INTEL-SA-01036"];
    const tcb: TcbView = { kind: "advisories", ids };
    const page = show(verificationView({ key_host: passed(proof({ tcb })) }));
    expect(page.facts()[0]?.at(-1)).toBe(
      "Intel lists advisories for the host's firmware level, which " +
        "lexe.cloud accepts: INTEL-SA-00837 and INTEL-SA-01036.",
    );
  });

  it("distinguishes a legacy desktop check from no desktop record", () => {
    const legacy = passed(proof({ desktop_wake: false }));
    const page = show(verificationView({ cloud_home: legacy }));
    expect(page.facts()).toEqual([
      [
        ...AZURE,
        "This desktop check passed without proof of a reservation for this " +
          "account.",
      ],
    ]);
    page.set({ verification: verificationView({ cloud_home: passed() }) });
    expect(page.facts()).toEqual([AZURE]);
  });

  it("shows a later failure above the verified desktop check", () => {
    const failed = {
      at: later,
      error: "The relay proved no release from the log",
    };
    const check = { ...passed(proof({ desktop_wake: true })), failed };
    const page = show(verificationView({ cloud_home: check }));
    const failure =
      "The last check, on Dec 8, 10:30 AM, failed. Reason: The relay proved " +
      "no release from the log. This device has given that host nothing " +
      "since.";
    expect(page.lines().slice(0, 2)).toEqual([failure, CHECKED]);
    expect(page.facts()).toEqual([
      [
        ...AZURE,
        "This check proved the VM had reserved the desktop for this account. " +
          "The proof covered only that boot.",
      ],
    ]);
  });

  it("shows a failure alone if no check passed", () => {
    const failed = { at: later, error: "Timed out." };
    const page = show(verificationView({ key_host: { passed: null, failed } }));
    expect(page.lines()).toContain(
      "The last check, on Dec 8, 10:30 AM, failed. Reason: Timed out. This " +
        "device has given that host nothing since.",
    );
    expect(page.lines()).not.toContain(KEY_HOST_UNCHECKED);
  });

  it("says a development build trusts any host", () => {
    const dev = { passed: { at, proof: null }, failed: null };
    const page = show(verificationView({ cloud_home: dev }));
    expect(page.facts()).toEqual([
      [
        "This development build's hosts send fake reports, so the build " +
          "trusts any host.",
      ],
    ]);
  });

  it("says a build without a log trusts any release", () => {
    const page = show(
      verificationView({ cloud_home: passed(proof({ release: null })) }),
    );
    expect(page.facts()).toEqual([
      [
        AZURE[0],
        AZURE[1],
        "This development build trusts any release.",
        AZURE[5],
      ],
    ]);
  });

  it("speaks of a computer only on an account that has one", () => {
    const page = show(verificationView());
    expect(page.lines()).not.toContain(COMPUTER);
    page.set({ verification: verificationView({ computer: true }) });
    expect(page.lines()).toContain(COMPUTER);
    expect(page.headings()).toContain("A computer of yours");
  });

  it("links out to lexe.cloud's pages and the release", () => {
    const outside = "_blank";
    const page = show(verificationView());
    expect(page.links()).toEqual([
      ["Verify a host", "https://lexe.cloud.test/verify", outside],
      ["The release log", "https://lexe.cloud.test/transparency", outside],
    ]);
    page.set({ verification: verificationView({ cloud_home: passed() }) });
    expect(page.links().at(-1)).toEqual([
      "Rebuild this release",
      "https://lexe.cloud.test/releases/0.4.2",
      outside,
    ]);
  });

  it("links to the release only by this UI's rule too", () => {
    const rebuild = (link: string) => {
      const release = {
        date: "2026-12-01",
        revision: "4f1c2a9e7b3d",
        image: "5a".repeat(32),
        link,
      };
      const cloud_home = passed(proof({ release }));
      const all = links(verificationView({ cloud_home }));
      return all.find((l) => l.label === "Rebuild this release")?.href;
    };
    const good = "https://lexe.cloud.test/releases/0.4.2";
    expect(rebuild(good)).toBe(good);
    expect(rebuild("http://lexe.cloud.test/releases/0.4.2")).toBeUndefined();
    expect(rebuild("https://lexe.cloud.test@evil.test/")).toBeUndefined();
    expect(rebuild("javascript:alert(1)")).toBeUndefined();
  });

  it("names the release log it trusts, closed", () => {
    const log = { name: "lexe.cloud/log", key: "ab".repeat(32) };
    const page = show(verificationView({ log }));
    const trusts = [...document.querySelectorAll("details")].at(-1);
    expect(trusts?.querySelector("summary")?.textContent).toBe(
      "What this app trusts",
    );
    expect(trusts?.hasAttribute("open")).toBe(false);
    expect(page.details()).toEqual([
      ["Release log", "lexe.cloud/log", "Public key", "ab".repeat(32)],
    ]);
  });
});

describe("The models", () => {
  type Change = Parameters<typeof enclavesView>[1];
  const view = (change: Change = {}) =>
    verificationView({ enclaves: enclavesView(at, change) });
  const reported = (change: Change = {}) => show(view(change));

  it("names the release from which the cloud home reports", () => {
    expect(UNREPORTED).toBe(unreported("0.0.53"));
    const page = show(verificationView({ enclaves_since: "0.0.60" }));
    expect(page.lines()).toContain(unreported("0.0.60"));
    expect(page.services()).toEqual([]);
  });

  it("shows a verified report, its measurements closed", () => {
    const page = reported();
    const lines = page.lines();
    expect(lines.filter((line) => line === MODELS)).toHaveLength(1);
    expect(lines).toContain(REPORTED);
    expect(lines).not.toContain(UNREPORTED);
    expect(page.services()).toEqual(["Models"]);
    expect(page.facts()).toEqual([VERIFIED]);
    const measurements = document.querySelector("li details");
    expect(measurements?.hasAttribute("open")).toBe(false);
    expect(page.details()).toEqual([
      [
        "Release digest",
        "93".repeat(32),
        "Enclave register",
        "e5".repeat(48),
        "HPKE key",
        "d0".repeat(32),
      ],
    ]);
  });

  it("links to Tinfoil's release beside its line", () => {
    reported();
    const link = document.querySelector<HTMLAnchorElement>(".facts a");
    expect(link?.textContent?.trim()).toBe("Tinfoil's release");
    expect(link?.href).toBe(
      "https://github.com/tinfoilsh/confidential-model-router/releases/tag/" +
        "v0.0.183",
    );
    expect(link?.target).toBe("_blank");
    expect(link?.rel).toBe("noopener noreferrer");
    expect(link?.closest("li")?.textContent).toContain(VERIFIED[1]);
  });

  it("links to the release only by this UI's rule too", () => {
    const page = reported();
    const linked = (change: Parameters<typeof enclaveReport>[0]) => {
      const report = enclaveReport(change);
      page.set({
        verification: view({ models: { state: "verified", report } }),
      });
      const link = document.querySelector(".facts a");
      return { facts: page.facts()[0], link };
    };
    expect(linked({ release_link: null }).link).toBeNull();
    const script = linked({ release_link: "javascript:alert(1)" });
    expect(script.link).toBeNull();
    const untagged = linked({ release: null, release_link: null });
    expect(untagged.facts[1]).toBe(
      "The enclave runs Tinfoil's published code: " +
        "tinfoilsh/confidential-model-router.",
    );
  });

  it("shows web search's report after the models'", () => {
    const host = "websearch.tinfoil.sh";
    const search = {
      state: "verified" as const,
      report: enclaveReport({ host, proxy: null }),
    };
    const page = reported({ search });
    expect(page.services()).toEqual(["Models", "Web search"]);
    const [models, searched] = page.facts();
    expect(models).toEqual(VERIFIED);
    expect(searched?.[0]).toBe(
      `Cloud's checker verified Tinfoil's enclave at ${host}, on ` +
        "Dec 8, 9:02 AM.",
    );
  });

  it("says each other state of a checker", () => {
    const failed =
      "Cloud has no report from its checker. Nothing goes to a model " +
      "unchecked, so if the checker has failed, the agent can't answer until " +
      "the checker recovers.";
    const states = [
      ["checking", "Cloud's checker is verifying Tinfoil's enclave."],
      ["failed", failed],
      ["direct", "Cloud sends to the provider directly, with no checker."],
      [
        "unknown",
        "Cloud reported a state that this version of the app can't show. " +
          "Update the app.",
      ],
    ] as const;
    const page = reported();
    for (const [state, line] of states) {
      page.set({ verification: view({ models: { state } }) });
      expect(page.lines()).toContain(line);
      expect(page.facts()).toEqual([]);
      const warned = document.querySelector("p.failed")?.textContent?.trim();
      expect(warned).toBe(state === "failed" ? failed : undefined);
    }
  });

  it("says a failed search checker fails only searches", () => {
    const page = reported({ search: { state: "failed" } });
    expect(page.services()).toEqual(["Models", "Web search"]);
    expect(page.lines()).toContain(
      "Cloud has no report from its checker. Nothing goes to the search " +
        "server unchecked, so if the checker has failed, searches fail until " +
        "the checker recovers.",
    );
  });
});
