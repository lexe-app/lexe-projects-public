// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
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

async function open(scenario: FakeScenario, fragment = "") {
  const app = await startApp(scenario, `/credits${fragment}`);
  await until(() =>
    expect(app.target.querySelector(".overview")).not.toBeNull(),
  );
  return app;
}

describe("the Credits overview on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("puts the plan and the balance before closed details", async () => {
    const { click, shows, target, text } = await open("signed_in");
    await shows("15,345 credits left");
    await shows("Weekly credits refill");
    await shows("$25 a month");
    await shows("Renews on");
    await shows("Buy credits");
    await until(() =>
      expect(
        [...target.querySelectorAll("details > summary")].map(words),
      ).toEqual([
        "Credit breakdown",
        "Manage plan",
        "Payment methods",
        "Model prices",
        "Activity",
      ]),
    );
    expect(text()).not.toContain("12,345 credits saved");
    expect(text()).not.toContain("1,000 credits are worth $1");
    expect(text()).not.toContain("Credits update after charges post.");
    click("Credit breakdown");
    await shows(
      "3,000 weekly credits left. Unused weekly credits expire at the refill.",
    );
    await shows(
      "12,345 credits saved. Saved credits carry over and are used after weekly credits.",
    );
    click("Model prices");
    await shows("1,000 credits are worth $1");
    const rows = [...target.querySelectorAll("tbody tr")].map((tr) =>
      [...tr.children].map(words),
    );
    expect(rows).toEqual([
      ["DeepSeek V4.1 Flash 1214", "1.3 900", "0.02 15", "3.0 2,175"],
      ["GLM 5.3", "3.8 2,700", "0.9 675", "12.1 8,625"],
      ["Kimi K3.1 Pro", "8.4 6,000", "0.8 600", "42.0 30,000"],
    ]);
    click("Activity");
    await shows("Credits update after charges post.");
    await until(() =>
      expect([...target.querySelectorAll(".entry .kind")].map(words)).toContain(
        "Cloud's computer",
      ),
    );
    await shows("75 credits each.");
  });

  it("keeps the Free amount and offer concise", async () => {
    const { click, shows, text } = await open("free_day_left");
    await shows("62 credits left");
    await shows("Back to 100");
    await shows("5,000 credits a week and your own cloud computer.");
    expect(text()).not.toContain("Credit breakdown");
    click("Start plan");
    await shows("How do you want to pay?");
  });

  const plans = [
    [
      "plan_due_card",
      "15,345 credits left",
      "Your $25 payment failed.",
      "Chat works until",
      "Review payment",
      false,
    ],
    [
      "plan_paused",
      "Out of credits",
      "Your $25 payment failed.",
      "Paused since",
      "Review payment",
      false,
    ],
    [
      "plan_renewal_off",
      "15,345 credits left",
      "Ends on",
      "Your chats stay.",
      "Buy credits",
      true,
    ],
    [
      "plan_comped",
      "15,345 credits left",
      "Free until",
      "Your chats stay.",
      "Buy credits",
      true,
    ],
    [
      "plan_lapsed",
      "Out of credits",
      "Ended on",
      "Your chats stay.",
      "Restart plan",
      false,
    ],
    [
      "plan_apple_retrying",
      "Out of credits",
      "Apple has been retrying your payment since",
      "Your chats stay.",
      "Review payment",
      false,
    ],
  ] as const;

  it.each(plans)(
    "shows the headline, plan and action for %s",
    async (scenario, balance, state, detail, action, refills) => {
      const { target } = await open(scenario);
      expect(words(target.querySelector(".overview .left"))).toBe(balance);
      const card = target.querySelector(".purchase")!;
      expect(words(card)).toContain(state);
      expect(words(card)).toContain(detail);
      if (scenario === "plan_apple_retrying") {
        expect(words(card)).not.toContain("a month");
      } else {
        expect(words(card)).toContain("$25 a month");
      }
      expect([...card.querySelectorAll("button")].map(words)).toEqual([action]);
      expect(
        words(target.querySelector(".overview"))?.includes(
          "Weekly credits refill",
        ),
      ).toBe(refills);
    },
  );

  it.each([
    ["plan_due_card", "$25"],
    ["plan_apple", null],
    ["plan_apple_retrying", null],
  ] as const)(
    "agrees on the held plan price in %s",
    async (scenario, price) => {
      const { click, shows, target } = await open(scenario);
      const card = words(target.querySelector(".purchase"))!;
      if (price === null) expect(card).not.toContain("a month");
      else expect(card).toContain(`${price} a month`);

      click("Manage plan");
      const terms =
        price === null
          ? "The plan includes 5,000 weekly credits."
          : `The plan is ${price} a month, and includes 5,000 weekly credits.`;
      await shows(terms);
      if (price === null) {
        expect(words(target.querySelector(".stands"))).not.toContain("a month");
      }
    },
  );

  it("opens the credit purchase directly from chat's action", async () => {
    const { shows, target } = await open("plan_week_spent", "#buy-credits");
    await shows("Out of credits");
    await shows("Weekly credits refill");
    await shows("From $10 to $1,000");
    expect(document.activeElement).toBe(target.querySelector(".extra input"));
  });

  it("opens the payment details directly from chat's action", async () => {
    const { shows, target } = await open("plan_paused", "#manage-plan");
    await shows("Retry now");
    expect(document.activeElement).toBe(
      [...target.querySelectorAll("summary")].find(
        (s) => words(s) === "Manage plan",
      ),
    );
  });
});
