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
      "3,000 of this week's 5,000 subscription credits, and 12,345 extra.",
      worth,
    ]);
    // The added credits, in plain words, and Add credits, then the plan.
    const cards = [...target.querySelectorAll(".credit-cards > .card")];
    expect(cards.map((card) => words(card.querySelector("h2")))).toEqual([
      "Added credits",
      "Plan",
      "Bitcoin wallet",
      "Model prices",
    ]);
    expect(words(cards[0]!.querySelector(".added"))).toBe("12,345 credits");
    expect(words(cards[0]!.querySelector("button"))).toBe("Add credits");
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

  it("shows the models' prices last before the history", {
    timeout: 30_000,
  }, async () => {
    const { target, flushSync } = await startApp("signed_in", "/credits");
    const prices = () => target.querySelector("[aria-labelledby=prices-title]");
    await until(() => {
      flushSync();
      expect(prices()?.querySelectorAll("tbody tr")).toHaveLength(3);
    });
    const card = prices()!;
    expect(card.nextElementSibling?.className).toContain("history");
    const rows = [...card.querySelectorAll("tbody tr")].map((tr) =>
      [...tr.children].map(words),
    );
    expect(rows).toEqual([
      ["DeepSeek V4.1 Flash", "1.3 900", "0.02 15", "3.0 2,175"],
      ["GLM 5.3", "3.8 2,700", "0.9 675", "12.1 8,625"],
      ["Kimi K3.1 Pro", "8.4 6,000", "0.8 600", "42.0 30,000"],
    ]);
  });

  it("says why nothing is left in its place", { timeout: 30_000 }, async () => {
    const { target } = await startApp("plan_used_up", "/credits");
    await until(() => expect(target.querySelector(".summary")).not.toBeNull());
    const summary = target.querySelector(".summary")!;
    expect([...summary.children].map(words)).toEqual([
      "This week's subscription credits are used up. Buy extra credits to " +
        "go on now, or wait for them to reset.",
      worth,
    ]);
  });
});
