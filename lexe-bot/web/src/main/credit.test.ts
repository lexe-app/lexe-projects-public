// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";
import { homeStatus } from "./homes";

describe("out of credit on the fake", () => {
  beforeEach(() => vi.resetModules());

  const BELOW_ZERO =
    "Your balance is 420 credits below zero. Buy extra credits to go on.";

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 15_000, interval: 20 });

  async function start() {
    const fake = await startFake("no_credit");
    await until(() => expect(fake.views.homes).toHaveLength(2));
    const find = (name: string) =>
      fake.views.homes.find((home) => home.name === name)!;
    return { ...fake, find };
  }

  it("shows the balance as out of credit", { timeout: 30_000 }, async () => {
    const { views } = await start();
    await until(() =>
      expect(views.credits?.summary?.standing.kind).toBe("out"),
    );
    expect(views.credits?.balance).toBe("−420 credits");
  });

  it("sends a refused cloud home to the credit page", async () => {
    const { views, dispatch, find } = await start();
    dispatch({ kind: "wake", home: find("Cloud").id });
    await until(() => expect(find("Cloud").state.kind).toBe("failed"));
    // Why, in the credit line's words and the core's.
    expect(homeStatus(find("Cloud"), views.credits)).toEqual({
      label: "Credit below zero",
      tone: "bad",
      detail: BELOW_ZERO,
      action: { kind: "credits" },
    });
  });

  it("ends a turn for want of credit", { timeout: 30_000 }, async () => {
    const { views, dispatch, find } = await start();
    const laptop = find("Work laptop").id;
    dispatch({ kind: "pair", home: laptop, code: "1234 5678" });
    await until(() => expect(find("Work laptop").state.kind).toBe("online"));
    dispatch({ kind: "select_home", home: laptop });
    dispatch({ kind: "send", chat: null, text: "A quick fact", model: null });

    const end = () =>
      views.blocks.items.find((block) => block.content.kind === "turn_end");
    await until(() => expect(end()).toBeDefined());
    expect(end()?.content).toMatchObject({
      outcome: { kind: "no_credit", message: BELOW_ZERO },
    });
    // The views' own announcer, which this test's start made afresh.
    const { live } = await import("../lib/announce.svelte");
    await until(() =>
      expect(live.message).toBe(`The agent stopped. ${BELOW_ZERO}`),
    );
  });
});
