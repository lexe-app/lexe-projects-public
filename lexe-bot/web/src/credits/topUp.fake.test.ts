// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

describe("top-ups on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 10 });

  it("says an amount as the core does", { timeout: 30_000 }, async () => {
    await startFake("signed_in");
    const wasm = await import("../../wasm/lexe_bot_wasm.js");
    expect(wasm.dollarWords(2500)).toBe("$25");
    expect(wasm.topUpCreditWords(2500)).toBe("25,000 credits");
  });

  it("starts a top-up's payment", { timeout: 30_000 }, async () => {
    const { views, dispatch } = await startFake("signed_in");
    await until(() => expect(views.credits?.can.top_up_by).toContain("card"));
    dispatch({ kind: "top_up", cents: 2500, method: "card" });
    await until(() =>
      expect(views.credits?.payment).toMatchObject({
        purpose: "top_up",
        price: "$25",
        buys: "25,000 credits",
      }),
    );
  });

  it("can't add credits without a plan", { timeout: 30_000 }, async () => {
    const { views, dispatch } = await startFake("plan_none");
    await until(() => expect(views.credits).not.toBeNull());
    expect(views.credits?.can.top_up_by).toEqual([]);
    // The core refuses it too, in its own words.
    dispatch({ kind: "top_up", cents: 2500, method: "card" });
    await until(() =>
      expect(views.credits?.payment?.state).toEqual({
        kind: "failed",
        error: { kind: "other", message: "Extra credits need an active plan." },
        why: "Extra credits need an active plan.",
      }),
    );
  });
});
