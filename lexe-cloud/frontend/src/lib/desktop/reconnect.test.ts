import { describe, expect, it } from "vitest";
import { type Attempt, RECONNECT_DELAYS_MS, reconnect } from "./reconnect";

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
