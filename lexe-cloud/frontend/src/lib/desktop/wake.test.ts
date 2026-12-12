import { describe, expect, it } from "vitest";
import type { Desktop } from "../api";
import { wakeFailureText, wakingText } from "./wake";

const asleep: Desktop = {
  instance_id: "01".repeat(16),
  data_disk_id: "02".repeat(16),
  tier: "shared",
  state: "asleep",
  placement: null,
  created_at: 1_700_000_000,
  sponsored_by: null,
  unattended: false,
};
const waking = (hostReady: boolean): Desktop => ({
  ...asleep,
  state: "waking",
  placement: {
    host_id: "03".repeat(16),
    tenant_id: "04".repeat(16),
    hostd_url: hostReady ? "https://10.0.0.4:7443" : null,
    host_ready: hostReady,
  },
});

describe("what the pages say of a wake", () => {
  it("says whether its host is starting or attaching the disk", () => {
    expect(wakingText(waking(false))).toBe(
      "Starting a host for your desktop, which takes about a minute.",
    );
    expect(wakingText(waking(true))).toBe(
      "Its host is up and attaching your disk.",
    );
  });

  it("says why the last wake failed, a reason it doesn't know as a host's", () => {
    const failed = (reason: string) =>
      wakeFailureText({ ...asleep, wake_failure: reason } as Desktop);
    expect(failed("no_capacity")).toBe(
      "Its last wake failed: no host was free. Wake it again in a few minutes.",
    );
    const hostFailed =
      "Its last wake failed: the host started for it didn't come up. Wake it again to try another.";
    expect(failed("host_failed")).toBe(hostFailed);
    expect(failed("no_power")).toBe(hostFailed);
  });

  it("says nothing of a wake that didn't fail", () => {
    expect(wakeFailureText(asleep)).toBeNull();
  });

  it("never names what the user needn't know", () => {
    const texts = [
      wakingText(waking(false)),
      wakingText(waking(true)),
      wakeFailureText({ ...asleep, wake_failure: "no_capacity" }),
      wakeFailureText({ ...asleep, wake_failure: "host_failed" }),
    ];
    for (const text of texts) {
      for (const word of ["tenant", "provision", "attest", "egress", "veth"]) {
        expect(text?.toLowerCase()).not.toContain(word);
      }
    }
  });
});
