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

/** The app on the credit page, in `scenario`, once its plan shows. */
async function credits(scenario: Parameters<typeof startApp>[0]) {
  vi.spyOn(window, "open").mockImplementation(() => null);
  const app = await startApp(scenario, "/credits");
  const { target, flushSync } = app;
  await until(() => {
    flushSync();
    expect(target.querySelector("section.plan")).not.toBeNull();
  });
  const plan = () => target.querySelector("section.plan")!;
  /** A chooser's radio of `name`, picked as a click picks it. */
  const pick = (name: string) => {
    const row = [...target.querySelectorAll(".chooser label.row")].find(
      (label) => words(label.querySelector(".name")) === name,
    );
    const radio = row?.querySelector("input");
    if (!radio) throw new Error(`No row ${name}`);
    radio.checked = true;
    radio.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
  };
  return { ...app, plan, pick };
}

describe("where payments show and what follows them, on the fake", () => {
  beforeEach(() => {
    vi.resetModules();
    vi.restoreAllMocks();
  });

  it("says why a payment failed in its chooser, until it closes", {
    timeout: 30_000,
  }, async () => {
    const { views, plan, click, shows, flushSync } =
      await credits("checkout_fails");
    click("Start plan");
    click("Continue to Stripe");
    await shows("Your $25 card payment didn't go through.");
    // In red, over the chooser's buttons, to try again or pick another.
    const alert = plan().querySelector(".chooser [role=alert]");
    expect(alert?.nextElementSibling?.className).toContain("buttons");
    click("Cancel");
    // Once the core lets the payment go.
    await until(() => {
      flushSync();
      expect(plan().querySelector(".chooser")).toBeNull();
    });
    expect(views.credits?.payment).toBeNull();
  });

  it('says a "Retry now" that failed in the plan\'s card', {
    timeout: 30_000,
  }, async () => {
    const { plan, click, shows } = await credits("plan_retry_fails");
    click("Review payment");
    await shows("Retry now");
    click("Retry now");
    await shows("We tried just now.");
    expect(words(plan())).toContain("Retry now");
    expect(plan().querySelector(".chooser")).toBeNull();
  });

  it("saves the plan's method, then says so", {
    timeout: 30_000,
  }, async () => {
    const { plan, click, pick, shows, text } = await credits("methods");
    click("Manage plan");
    click("Change");
    pick("Coinos");
    click("Use Coinos");
    await shows("Saving…");
    await shows("Payment method changed");
    expect(plan().querySelector(".chooser")).toBeNull();
    expect(words(plan().querySelector(".setting .value"))).toBe("Coinos");
    expect(text()).not.toContain("Saving…");
  });

  it("buys extra credits from a wallet, then says so and closes", {
    timeout: 30_000,
  }, async () => {
    const { target, click, shows, flushSync } = await credits("methods");
    click("Buy extra credits");
    // Coinos, picked for extra credits before, pays at once.
    click("Pay $25 with Coinos");
    await shows("Paid. 25,000 credits were added.");
    await until(() => {
      flushSync();
      expect(target.querySelector(".extra form")).toBeNull();
    });
  });

  it("keeps a payment in its place as the page is left and come back to", {
    timeout: 30_000,
  }, async () => {
    const { plan, click, shows, flushSync, target } =
      await credits("plan_none");
    click("Start plan");
    click("Continue to Stripe");
    await shows("Waiting for Stripe…");

    const { navigate } = await import("../lib/router.svelte");
    navigate("/");
    flushSync();
    await until(() =>
      expect(target.querySelector(".chat-page")).not.toBeNull(),
    );
    navigate("/credits");
    await until(() => {
      flushSync();
      expect(words(plan().querySelector(".chooser .panel"))).toContain(
        "Waiting for Stripe…",
      );
    });

    // Cancel ends the payment; the chooser's own closes it.
    click("Cancel");
    await shows("Continue to Stripe");
    click("Cancel");
    expect(plan().querySelector(".chooser")).toBeNull();
  });

  it("shows a payment by what it is for, where no place is known", {
    timeout: 30_000,
  }, async () => {
    const { target, dispatch, flushSync } = await credits("signed_in");
    // As after a reload: the core has it, this page doesn't.
    dispatch({ kind: "buy_credits", cents: 4000, by: { kind: "card" } });
    await until(() => {
      flushSync();
      expect(words(target.querySelector(".extra .panel"))).toContain(
        "Waiting for Stripe…",
      );
    });
    const amount = target.querySelector<HTMLInputElement>(".extra input");
    expect(amount?.value).toBe("40");
    expect(target.querySelectorAll(".chooser")).toHaveLength(1);
  });
});
