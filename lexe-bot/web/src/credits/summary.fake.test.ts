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
    "1,000 credits are worth $1. Credits pay for your agent's models and " +
    "web searches, and for the time Cloud's computer is awake and the data " +
    "that it sends.";

  it("says what is left and where it comes from, then what a credit is", {
    timeout: 30_000,
  }, async () => {
    const { target, flushSync } = await startApp("signed_in", "/credits");
    // Once the history's first page shows, compute among its rows.
    const kinds = () => [...target.querySelectorAll(".entry .kind")].map(words);
    await until(() => {
      flushSync();
      expect(kinds()).toContain("Cloud's computer");
    });
    const summary = target.querySelector(".summary");
    expect([...summary!.children].map(words)).toEqual([
      "You have 15,345 credits",
      "3,000 of this week's 5,000 weekly credits are left, and 12,345 are " +
        "extra credits.",
      worth,
    ]);
    const plan = [...target.querySelectorAll(".plan p")].map(words);
    expect(plan).toContain(
      "The plan is $25 a month, and includes 5,000 weekly credits.",
    );
    expect(plan).toContainEqual(
      expect.stringMatching(/^3,000 of 5,000 credits left · resets \w/),
    );
    expect(words(target.querySelector(".history .kinds"))).toBe(
      "Cloud's computer is the time that the computer is awake, and the " +
        "data that it sends. Models is what the AI models charge for your " +
        "agent's replies, and what your agent's web searches cost, 75 " +
        "credits each.",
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
      ["DeepSeek V4.1 Flash 1214", "1.3 900", "0.02 15", "3.0 2,175"],
      ["GLM 5.3", "3.8 2,700", "0.9 675", "12.1 8,625"],
      ["Kimi K3.1 Pro", "8.4 6,000", "0.8 600", "42.0 30,000"],
    ]);
  });

  it("says why nothing is left in its place", { timeout: 30_000 }, async () => {
    const { target } = await startApp("plan_used_up", "/credits");
    await until(() => expect(target.querySelector(".summary")).not.toBeNull());
    const summary = target.querySelector(".summary")!;
    expect([...summary.children].map(words)).toEqual([
      "This week's credits are used up. Buy extra credits to " +
        "go on now, or wait for the weekly credits to reset.",
      worth,
    ]);
  });
});
