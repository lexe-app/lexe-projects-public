// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
// `makeClient` binds the core's words for amounts, so bind them here.
vi.mock("../lib/client", async (actual) => {
  const wasm = await import("../../wasm/lexe_bot_wasm.js");
  return {
    ...(await actual<object>()),
    makeClient,
    dollarWords: wasm.dollarWords,
    topUpCreditWords: wasm.topUpCreditWords,
  };
});

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

describe("the credit page, on the fake", () => {
  beforeEach(() => vi.resetModules());

  const worth =
    "1,000 credits are worth $1. Your agent's models and web searches use " +
    "them, as do its cloud computer's time awake and the data it sends.";

  it("says what is left and where it comes from, then what a credit is", {
    timeout: 30_000,
  }, async () => {
    const { target, flushSync } = await startApp("signed_in", "/credits");
    // Once the history's first page shows, compute among its rows.
    const kinds = () => [...target.querySelectorAll(".entry .kind")].map(words);
    await until(() => {
      flushSync();
      expect(kinds()).toContain("Cloud computer");
    });
    const summary = target.querySelector(".summary");
    expect([...summary!.children].map(words)).toEqual([
      "15,345 credits left",
      "3,000 of this week's 5,000, and 12,345 added.",
      worth,
    ]);
    const plan = [...target.querySelectorAll(".plan p")].map(words);
    expect(plan).toContain("$25 a month, with 5,000 credits each week.");
    expect(plan).toContainEqual(
      expect.stringMatching(/^3,000 of 5,000 credits left · resets \w/),
    );
    expect(words(target.querySelector(".history .kinds"))).toBe(
      "Cloud computer is the time your agent's computer is awake, and the " +
        "data it sends. Models is what the AI models charge for its replies, " +
        "and what its web searches cost, 75 credits each.",
    );
  });

  it("says why nothing is left in its place", { timeout: 30_000 }, async () => {
    const { target } = await startApp("plan_used_up", "/credits");
    await until(() => expect(target.querySelector(".summary")).not.toBeNull());
    const summary = target.querySelector(".summary")!;
    expect([...summary.children].map(words)).toEqual([
      "This week's allowance is used up. Add credits to go on now, or wait " +
        "for it to reset.",
      worth,
    ]);
  });
});
