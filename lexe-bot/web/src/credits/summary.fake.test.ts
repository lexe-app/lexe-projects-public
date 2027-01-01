// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";
import { weeklyFigure } from "../test/credits";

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

/** The weekly credits' bar, in percent. */
const bar = (target: Element) =>
  target.querySelector("[role=progressbar]")?.getAttribute("aria-valuenow") ??
  undefined;

async function open(scenario: FakeScenario, fragment = "") {
  const app = await startApp(scenario, `/credits${fragment}`);
  await until(() =>
    expect(app.target.querySelector(".overview")).not.toBeNull(),
  );
  return app;
}

describe("the Credits overview on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("puts the plan, the balance and its parts before closed details", async () => {
    const { click, shows, target, text } = await open("signed_in");
    await shows("15,345 credits left");
    await until(() =>
      expect(
        [...target.querySelectorAll(".top, .overview, .part")].map((part) =>
          words(part)?.replace(/(Refills|Renews on) [^.]+/, "$1 <time>"),
        ),
      ).toEqual([
        "Plan Active $25 a month Renews on <time>.",
        "15,345 credits left",
        "Weekly credits 3,000 of 5,000 left Refills <time>.",
        "Extra credits 12,345 Used after weekly credits. " +
          "They carry over from week to week. Buy extra credits",
      ]),
    );
    // The bar shows what is left.
    expect(bar(target)).toBe("60");
    await until(() =>
      expect(
        [...target.querySelectorAll("details > summary")].map(words),
      ).toEqual(["Manage plan", "Payment methods", "Model prices", "Activity"]),
    );
    expect(text()).not.toContain("1,000 credits are worth $1");
    expect(text()).not.toContain("Credits update after charges post.");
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
    const { click, shows, target, text } = await open("free_day_left");
    await shows("62 credits left");
    await shows("Back to 100");
    await shows("5,000 credits a week and your own cloud computer.");
    expect(text()).not.toContain("Weekly credits");
    expect(text()).not.toContain("Extra credits");
    expect(bar(target)).toBeUndefined();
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
      null,
      true,
    ],
    [
      "plan_comped",
      "15,345 credits left",
      "Free until",
      "Your chats stay.",
      null,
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
      const card = target.querySelector(".top")!;
      expect(words(card)).toContain(state);
      expect(words(card)).toContain(detail);
      if (scenario === "plan_apple_retrying") {
        expect(words(card)).not.toContain("a month");
      } else {
        expect(words(card)).toContain("$25 a month");
      }
      expect([...card.querySelectorAll("button")].map(words)).toEqual(
        action ? [action] : [],
      );
      const buy = target.querySelector(".extra button");
      expect(words(buy)).toBe(refills ? "Buy extra credits" : undefined);
      expect(words(target)?.includes("Refills ")).toBe(refills);
    },
  );

  it.each([
    ["signed_in", "Active", "ok"],
    ["plan_due_card", "Payment due", "warn"],
    ["plan_paused", "Paused", "warn"],
    ["plan_lapsed", "Ended", ""],
    ["free_trial", "Free", ""],
    ["plan_none", "No plan", ""],
  ] as const)(
    "says the plan's status in %s: %s",
    async (scenario, status, tone) => {
      const { target } = await open(scenario);
      const pill = target.querySelector(".top h2 .pill")!;
      expect(words(pill)).toBe(status);
      const tones = ["ok", "warn", "bad"];
      expect(tones.filter((t) => pill.classList.contains(t))).toEqual(
        tone ? [tone] : [],
      );
    },
  );

  it("heads each panel with its fact, and supports it below", async () => {
    const { target } = await open("signed_in");
    const parts = [...target.querySelectorAll(".part")].map((part) =>
      [...part.children].map((row) => [
        row.className.split(" ")[0],
        words(row),
      ]),
    );
    expect(parts).toEqual([
      [
        ["fact", "Weekly credits 3,000 of 5,000 left"],
        ["support", expect.stringMatching(/^Refills /)],
      ],
      [
        ["fact", "Extra credits 12,345"],
        ["support", expect.stringMatching(/^Used after .* Buy extra credits$/)],
      ],
    ]);
  });

  it.each([
    ["signed_in", "3,000"],
    ["plan_extra_in_use", "0"],
    ["plan_used_up", "0"],
    ["plan_due_card", "3,000"],
  ] as const)(
    "leads the week's figure with what is left in %s",
    async (scenario, left) => {
      const { target } = await open(scenario);
      expect(weeklyFigure(target)).toEqual({
        left,
        total: "of 5,000 left",
        heard: `${left} of 5,000 left`,
      });
    },
  );

  const standings = [
    ["plan_no_extra", "3,000 credits left", "3,000 of 5,000 left", "60", "0"],
    [
      "plan_extra_in_use",
      "8,765 credits left",
      "0 of 5,000 left",
      "0",
      "8,765",
    ],
    ["plan_week_spent", "Out of credits", "0 of 5,000 left", "0", "0"],
    [
      "plan_used_up",
      "Out of credits You owe 1,234 credits.",
      "0 of 5,000 left",
      "0",
      "0",
    ],
    [
      "no_credit",
      "Out of credits You owe 420 credits.",
      "0 of 5,000 left",
      "0",
      "0",
    ],
  ] as const;

  it.each(standings)(
    "shows the balance and its parts for %s",
    async (scenario, overview, weekly, percent, extra) => {
      const { target } = await open(scenario);
      expect(words(target.querySelector(".overview"))).toBe(overview);
      const facts = [...target.querySelectorAll(".part > .fact")];
      expect(facts.map(words)).toEqual([
        `Weekly credits ${weekly}`,
        `Extra credits ${extra}`,
      ]);
      expect(bar(target)).toBe(percent);
    },
  );

  it.each([
    ["plan_paused", "once the plan is paid"],
    ["plan_none", "with a plan"],
    ["plan_lapsed", "with a plan"],
    ["computer_deleted", "with a plan"],
    ["plan_apple_retrying", "with a plan"],
  ] as const)(
    "keeps the extra credits for a plan in %s",
    async (scenario, when) => {
      const { target } = await open(scenario);
      expect([...target.querySelectorAll(".part h2")].map(words)).toEqual([
        "Extra credits",
      ]);
      expect(words(target.querySelector(".part:has(.waits)"))).toBe(
        `Extra credits 12,345 Extra credits are kept, and work again ${when}.`,
      );
      expect(bar(target)).toBeUndefined();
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
      const card = words(target.querySelector(".top"))!;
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
    await shows("Used up. Refills");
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
