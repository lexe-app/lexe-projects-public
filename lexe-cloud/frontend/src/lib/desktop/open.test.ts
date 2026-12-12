import { describe, expect, it } from "vitest";
import { ApiError, ErrorCode, type HostdTenantState } from "../api";
import type { ProvisionKeyResponse } from "./api";
import {
  DiskNotAttachedError,
  FOLLOW_POLL_MS,
  type OpenSteps,
  openDesktop,
} from "./open";

type Disk = ProvisionKeyResponse["data_disk"];

/**
 * A fake host and page, for a desktop that is `awake`, or else waking. The
 * host opens a session once it has the root secret. Its keys are for the
 * data disks `disks` in turn, and it reports the tenants `tenants` in turn,
 * the last of each again after. A provision fails with `provisionError`, if
 * given. `calls` records each step, in order, and each `wait`.
 */
function fake({
  awake = true,
  hasSecret = false,
  disks = ["existing"] as Disk[],
  tenants = [null] as (HostdTenantState | null)[],
  provisionError = undefined as ApiError | undefined,
} = {}) {
  const calls: string[] = [];
  let keys = 0;
  let looks = 0;
  const steps: OpenSteps<string, string> = {
    awake,
    verify: async () => {
      calls.push("verify");
      return "host";
    },
    session: async (host) => {
      calls.push(`session with ${host}`);
      if (!hasSecret) {
        throw new ApiError(403, ErrorCode.NotOwner, "Not the owner");
      }
      return "channel";
    },
    tenant: async () => {
      const tenant = tenants[Math.min(looks, tenants.length - 1)];
      looks += 1;
      calls.push(`tenant ${tenant?.state ?? "none"}`);
      return tenant;
    },
    provisionKey: async (host) => {
      const data_disk = disks[Math.min(keys, disks.length - 1)];
      keys += 1;
      calls.push(`key ${keys} from ${host}`);
      return { provision_pk: `pk ${keys}`, data_disk, sig: "sig" };
    },
    seal: async (host, key) => {
      calls.push(`seal to ${key.provision_pk} of ${host}`);
      return { tenant_id: "01", sealed: key.provision_pk };
    },
    provision: async (sealed) => {
      calls.push(`provision ${sealed.sealed}`);
      if (provisionError) throw provisionError;
      hasSecret = true;
    },
    onStep: (step) => calls.push(`say ${step}`),
  };
  const wait = async (ms: number) => {
    calls.push(`wait ${ms}`);
  };
  return { steps, calls, wait };
}

const OPENED = { host: "host", channel: "channel" };
const STARTING: HostdTenantState = { state: "starting" };
const RUNNING: HostdTenantState = { state: "running" };
const FAILED: HostdTenantState = { state: "failed", message: "Stopped" };

describe("opening an awake desktop", () => {
  it("opens a desktop its host knows", async () => {
    const { steps, calls } = fake({ hasSecret: true });
    expect(await openDesktop(steps)).toEqual(OPENED);
    expect(calls).toEqual(["verify", "say connecting", "session with host"]);
  });

  it("gives its host the host secret first, if it needs it", async () => {
    const { steps, calls } = fake();
    expect(await openDesktop(steps)).toEqual(OPENED);
    expect(calls).toEqual([
      "verify",
      "say connecting",
      "session with host",
      "say sending",
      "key 1 from host",
      "seal to pk 1 of host",
      "say unlocking",
      "provision pk 1",
      "say connecting",
      "session with host",
    ]);
  });

  it("sets up a new desktop unasked", async () => {
    const { steps, calls } = fake({ disks: ["blank"] });
    expect(await openDesktop(steps)).toEqual(OPENED);
    expect(calls.slice(3)).toEqual([
      "say sending",
      "key 1 from host",
      "seal to pk 1 of host",
      "say formatting",
      "provision pk 1",
      "say connecting",
      "session with host",
    ]);
  });

  it("sends nothing if the host's key fails its check", async () => {
    const { steps, calls } = fake();
    steps.seal = async () => {
      calls.push("seal");
      throw new Error("Failed a security check");
    };
    await expect(openDesktop(steps)).rejects.toThrow("security check");
    expect(calls.at(-1)).toBe("seal");
  });

  it("passes other errors through", async () => {
    const { steps, calls } = fake();
    const asleep = new ApiError(409, ErrorCode.NotAwake, "Not awake");
    steps.session = async () => {
      calls.push("session");
      throw asleep;
    };
    await expect(openDesktop(steps)).rejects.toBe(asleep);
    expect(calls).toEqual(["verify", "say connecting", "session"]);
  });
});

describe("opening a desktop while its disk attaches", () => {
  it("gives its host the host secret before the disk arrives", async () => {
    const { steps, calls } = fake({ awake: false, disks: ["absent"] });
    expect(await openDesktop(steps)).toEqual(OPENED);
    expect(calls).toEqual([
      "verify",
      "tenant none",
      "say sending",
      "key 1 from host",
      "seal to pk 1 of host",
      "say starting",
      "provision pk 1",
      "say connecting",
      "session with host",
    ]);
  });

  it("follows a start begun without it, as for an unattended wake", async () => {
    const { steps, calls, wait } = fake({
      awake: false,
      hasSecret: true,
      tenants: [{ state: "waiting_for_disk" }, STARTING, RUNNING],
    });
    expect(await openDesktop(steps, wait)).toEqual(OPENED);
    expect(calls).toEqual([
      "verify",
      "tenant waiting_for_disk",
      "say attaching",
      `wait ${FOLLOW_POLL_MS}`,
      "tenant starting",
      "say starting",
      `wait ${FOLLOW_POLL_MS}`,
      "tenant running",
      "say connecting",
      "session with host",
    ]);
  });

  it("starts a desktop that failed again", async () => {
    const { steps, calls } = fake({ awake: false, tenants: [FAILED] });
    expect(await openDesktop(steps)).toEqual(OPENED);
    expect(calls).toContain("provision pk 1");
  });

  it("follows the start once the relay stops waiting", async () => {
    const { steps, calls, wait } = fake({
      awake: false,
      hasSecret: true,
      tenants: [null, STARTING, RUNNING],
      provisionError: new ApiError(502, ErrorCode.HostUnreachable),
    });
    expect(await openDesktop(steps, wait)).toEqual(OPENED);
    expect(calls.slice(6)).toEqual([
      "provision pk 1",
      "tenant starting",
      "say starting",
      `wait ${FOLLOW_POLL_MS}`,
      "tenant running",
      "say connecting",
      "session with host",
    ]);
  });

  it("gives up on a disk that never arrives", async () => {
    const { steps, calls, wait } = fake({
      awake: false,
      tenants: [{ state: "waiting_for_disk" }],
    });
    await expect(openDesktop(steps, wait)).rejects.toThrow(
      DiskNotAttachedError,
    );
    // Well past the minute Azure has taken to list a new disk.
    const waits = calls.filter((call) => call.startsWith("wait")).length;
    expect(waits * FOLLOW_POLL_MS).toBeGreaterThanOrEqual(90_000);
    expect(calls.some((call) => call.startsWith("provision"))).toBe(false);
  });
});
