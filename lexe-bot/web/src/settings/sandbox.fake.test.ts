// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import { sandboxLine, stillAsking } from "./sandbox";

describe("a machine home's sandbox on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 10 });

  /** The fake's homes, once the laptop is online. */
  async function start(scenario: FakeScenario) {
    const fake = await startFake(scenario);
    const find = (name: string) =>
      fake.views.homes.find((home) => home.name === name)!;
    await until(() => expect(find("Work laptop")?.state.kind).toBe("online"));
    return { ...fake, find };
  }

  it("says the laptop's programs are sandboxed", {
    timeout: 30_000,
  }, async () => {
    const { views, find } = await start("sandbox_in_force");
    await until(() =>
      expect(sandboxLine(find("Work laptop"))).toBe(
        "On Work laptop, the agent runs programs in a sandbox.",
      ),
    );
    expect(sandboxLine(find("Cloud"))).toBeNull();
    expect(stillAsking(views.homes)).toEqual([]);
  });

  it("says why it has none, and what asks", { timeout: 30_000 }, async () => {
    const { views, find } = await start("sandbox_off");
    await until(() =>
      expect(sandboxLine(find("Work laptop"))).toBe(
        "On Work laptop, the agent runs programs without a sandbox, so " +
          "it asks before each use of shell and search. Reason: " +
          "bubblewrap can't run here: user namespaces are off.",
      ),
    );
    expect(stillAsking(views.homes)).toEqual([
      "On Work laptop, the agent runs programs without a sandbox, so it " +
        "still asks before each use of shell and search.",
    ]);
  });

  it("says nothing of a home that hasn't said", {
    timeout: 30_000,
  }, async () => {
    const { views } = await startFake("signed_in");
    await until(() => expect(views.homes).toHaveLength(2));
    expect(views.homes.map(sandboxLine)).toEqual([null, null]);
  });
});
