// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import { depositLines } from "./deposit";

describe("the key with lexe.cloud on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 5 });

  /** The fake, with every set of lines its settings showed, in order. */
  async function start(scenario: FakeScenario) {
    const fake = await startFake(scenario);
    const shown: string[][] = [];
    const watch = setInterval(() => {
      const settings = fake.views.settings;
      if (!settings) return;
      const lines = depositLines(settings, null);
      if (JSON.stringify(shown.at(-1)) !== JSON.stringify(lines)) {
        shown.push(lines);
      }
    }, 2);
    await until(() => expect(shown.length).toBeGreaterThan(0));
    const stop = () => clearInterval(watch);
    return { ...fake, shown, stop };
  }

  const kept = /^lexe\.cloud holds Cloud's key until /;
  const earlier =
    /^An earlier copy of Cloud's key stays with lexe\.cloud until /;

  it("says the key kept", { timeout: 30_000 }, async () => {
    const { shown, stop } = await start("deposit_kept");
    stop();
    expect(shown[0]).toEqual([expect.stringMatching(kept)]);
  });

  it("says an earlier copy", { timeout: 30_000 }, async () => {
    const { shown, stop } = await start("deposit_earlier");
    stop();
    expect(shown[0]).toEqual([
      expect.stringMatching(kept),
      expect.stringMatching(earlier),
    ]);
  });

  it("says why the key isn't kept", { timeout: 30_000 }, async () => {
    const { views, dispatch, shown, stop } = await start("deposit_failed");
    stop();
    expect(shown[0]).toEqual([
      expect.stringMatching(
        /^Couldn't give Cloud's key to lexe\.cloud\. Reason: /,
      ),
    ]);
    const cloud = views.homes.find((home) => home.kind === "cloud")!;
    dispatch({
      kind: "save_routine",
      id: null,
      home: cloud.id,
      schedule: { kind: "at", at: 0 },
      prompt: "Water the plants",
      name: null,
      posts: { kind: "fresh" },
      enabled: true,
      auto: false,
    });
    await until(() => expect(views.routines[0]?.waits_for_device).toBe(true));
  });

  it("waits for this device to leave it", { timeout: 30_000 }, async () => {
    const { shown, stop } = await start("signed_in");
    stop();
    expect(shown[0]).toEqual([
      "So that routines can start Cloud while your devices are off, this " +
        "device gives Cloud's key to lexe.cloud, the service that runs " +
        "Cloud, the next time this device reaches Cloud.",
    ]);
  });
});
