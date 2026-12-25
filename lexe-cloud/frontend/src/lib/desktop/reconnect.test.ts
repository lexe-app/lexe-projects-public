import { describe, expect, it, vi } from "vitest";
import type { Desktop } from "../api";
import type { Wake } from "./desktop";
import {
  type Attempt,
  idleSleep,
  RECONNECT_DELAYS_MS,
  reconnect,
  retryWake,
} from "./reconnect";

/** `reconnect` with attempts that come to `outcomes` in turn, and no waits. */
async function run(outcomes: Attempt[]) {
  const waits: number[] = [];
  let attempts = 0;
  const opened = await reconnect(
    async () => outcomes[attempts++] ?? "retry",
    RECONNECT_DELAYS_MS,
    async (ms) => {
      waits.push(ms);
    },
  );
  return { opened, attempts, waits };
}

describe("reconnecting a dropped desktop", () => {
  it("tries a few times over about half a minute, then gives up", async () => {
    const { opened, attempts, waits } = await run([]);
    expect(opened).toBe(false);
    expect(attempts).toBe(5);
    expect(waits).toEqual(RECONNECT_DELAYS_MS);
    expect(waits.reduce((sum, ms) => sum + ms, 0)).toBe(30_000);
  });

  it("stops once the desktop opens", async () => {
    const { opened, attempts } = await run(["retry", "retry", "opened"]);
    expect(opened).toBe(true);
    expect(attempts).toBe(3);
  });

  it("stops once there is no point, as when the desktop fell asleep", async () => {
    const { opened, attempts } = await run(["retry", "stop"]);
    expect(opened).toBe(false);
    expect(attempts).toBe(2);
  });
});

describe("the wake that lost its connection", () => {
  const wake: Wake = {
    owner: "account",
    container_id: "tenant",
    instance_id: "desktop",
    data_disk_id: "disk",
  };
  it("stops retrying on sleep and keeps the idle explanation only for this desktop", async () => {
    const sleeping: Desktop = {
      instance_id: wake.instance_id,
      data_disk_id: wake.data_disk_id,
      tier: "shared",
      state: "sleeping",
      placement: {
        host_id: "host",
        tenant_id: wake.container_id,
        hostd_url: null,
        host_ready: true,
      },
      created_at: 0,
      sponsored_by: null,
      unattended: false,
    };
    const asleep = { ...sleeping, state: "asleep" as const, placement: null };
    let target: Wake | null = wake;
    const open = vi.fn();
    const result = await retryWake(
      wake,
      () => target,
      async () => {
        target = null;
      },
      open,
    );
    expect(result).toBe("stop");
    expect(open).not.toHaveBeenCalled();
    expect(idleSleep(wake, wake.owner, sleeping)).toBe(true);
    expect(idleSleep(wake, wake.owner, asleep)).toBe(true);
    expect(idleSleep(wake, "other", asleep)).toBe(false);
    expect(idleSleep(wake, undefined, asleep)).toBe(false);
    expect(
      idleSleep({ ...wake, container_id: "other" }, wake.owner, sleeping),
    ).toBe(false);
    expect(
      idleSleep({ ...wake, instance_id: "other" }, wake.owner, asleep),
    ).toBe(false);
    expect(
      idleSleep({ ...wake, data_disk_id: "other" }, wake.owner, asleep),
    ).toBe(false);
    expect(idleSleep(wake, wake.owner, { ...sleeping, state: "awake" })).toBe(
      false,
    );
  });

  it.each([
    "owner",
    "container_id",
    "instance_id",
    "data_disk_id",
    "invalidated",
  ])("stops before or during a refresh when %s changes", async (field) => {
    const other =
      field === "invalidated" ? null : { ...wake, [field]: "changed" };
    const open = vi.fn();
    const refresh = vi.fn();
    expect(await retryWake(wake, () => other, refresh, open)).toBe("stop");
    expect(refresh).not.toHaveBeenCalled();
    let target: Wake | null = wake;
    expect(
      await retryWake(
        wake,
        () => target,
        async () => {
          target = other;
        },
        open,
      ),
    ).toBe("stop");
    expect(open).not.toHaveBeenCalled();
  });
});
