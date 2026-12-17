// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

describe("extra credits on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 10 });

  it("says an amount as the core does", { timeout: 30_000 }, async () => {
    await startFake("signed_in");
    const wasm = await import("../../wasm/lexe_bot_wasm.js");
    expect(wasm.dollarWords(2500)).toBe("$25");
    expect(wasm.topUpCreditWords(2500)).toBe("25,000 credits");
  });

  it("starts a payment for extra credits", { timeout: 30_000 }, async () => {
    const { views, dispatch } = await startFake("signed_in");
    await until(() => expect(views.credits?.methods.card).not.toBeNull());
    dispatch({ kind: "buy_credits", cents: 2500, by: { kind: "card" } });
    await until(() =>
      expect(views.credits?.payment).toMatchObject({
        purpose: "top_up",
        price: "$25",
        buys: "25,000 credits",
      }),
    );
  });
});
