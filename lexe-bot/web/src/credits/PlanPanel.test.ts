// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  CreditsView,
  PaymentView,
  PlanFailureView,
} from "../../wasm/lexe_bot_wasm.js";
import {
  activePlan,
  creditsView,
  duePlan,
  planView,
  VISA,
  walletView,
} from "../test/credits";
import { render } from "../test/mount.svelte";
import PlanPanel from "./PlanPanel.svelte";
import { forgetPlaces, places } from "./places.svelte";

const sent = vi.hoisted(() => [] as unknown[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
  views: { homes: [] },
  onAccountGone: () => () => {},
}));
vi.mock("../lib/client", () => ({
  dollarWords: (cents: number) => `$${cents / 100}`,
  topUpCreditWords: (cents: number) => `${cents * 10} credits`,
  qrCode: () => ({ size: 1, dark: [true] }),
  endWallet: null,
}));
const confirmed = vi.hoisted(() => ({ answer: true, asked: [] as unknown[] }));
vi.mock("../ui/confirm", () => ({
  confirmDialog: async (options: unknown) => {
    confirmed.asked.push(options);
    return confirmed.answer;
  },
}));

const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;
/** The clock the tests hold: the day before `DEC_4`. */
const NOW = Date.UTC(2026, 11, 3, 12);

/** No plan, with a card or a wallet to add. */
function credits(change: Partial<CreditsView> = {}): CreditsView {
  const base = creditsView(null);
  return {
    ...base,
    can: { ...base.can, add_card: true, connect_wallet: true },
    ...change,
  };
}

/**
 * The plan as `plan` says, paid for by Alby Hub, with Coinos and a Visa,
 * but as `change` says; a card may be added once none is saved.
 */
function subscribed(
  plan: CreditsView["plan"],
  change: Partial<CreditsView> = {},
): CreditsView {
  const methods = {
    card: VISA,
    wallets: [walletView(1), walletView(2, { name: "Coinos" })],
    plan: { kind: "wallet", id: 1 } as const,
    top_up: null,
  };
  const view = credits({ plan, methods, ...change });
  return { ...view, can: { ...view.can, add_card: !view.methods.card } };
}

function payment(change: Partial<PaymentView>): PaymentView {
  return {
    purpose: "plan",
    method: "wallet",
    price: "$25",
    months: 1,
    buys: "1 month",
    sats: null,
    state: { kind: "charging" },
    wallet: "Alby Hub",
    ...change,
  };
}

const failure: PlanFailureView = {
  at: DEC_4 - 86_400,
  wallet: "Alby Hub",
  price: "$25",
  why: "No budget",
  next_attempt_at: null,
};

/** Each radio's name, and whether it is picked. */
const radios = (target: HTMLElement) =>
  [...target.querySelectorAll<HTMLInputElement>("input[type=radio]")].map(
    (radio) => [
      radio.closest("label")?.querySelector(".name")?.textContent?.trim(),
      radio.checked,
    ],
  );

/** The lines of the red or amber card, in order. */
const alert = (target: HTMLElement) =>
  [...target.querySelectorAll("[role=alert] p")].map((p) =>
    p.textContent?.replace(/\s+/g, " ").trim(),
  );

/** Picks the radio of `key`, as a click on it does. */
function pick(target: HTMLElement, key: string) {
  const radio = target.querySelector<HTMLInputElement>(`input[value="${key}"]`);
  if (!radio) throw new Error(`No radio ${key}`);
  radio.checked = true;
  radio.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
}

describe("the plan's panel", () => {
  let open: ReturnType<typeof vi.spyOn>;
  beforeEach(() => {
    forgetPlaces();
    sent.length = 0;
    confirmed.answer = true;
    confirmed.asked.length = 0;
    open = vi.spyOn(window, "open").mockImplementation(() => null);
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
  });
  afterEach(() => vi.useRealTimers());

  it("offers the plan, and starts it by the way picked", () => {
    const { target, click, set } = render(PlanPanel, { credits: credits() });
    const offer = target.querySelector(".offer");
    expect(offer?.textContent?.replace(/\s+/g, " ").trim()).toBe(
      "$25 a month Cancel any time. Your own cloud computer, storage " +
        "included 5,000 credits each week. We use these credits before your " +
        "extra credits. Unused weekly credits don't roll over.",
    );
    click("Start the plan");
    expect(radios(target)).toEqual([
      ["Add a card", true],
      ["Connect a wallet", false],
    ]);
    click("Continue to Stripe");
    expect(sent).toEqual([{ kind: "pay_plan", by: { kind: "card" } }]);
    expect(open).toHaveBeenCalledWith("about:blank", "_blank");

    // Its payment shows in the buttons' place.
    const url = "https://checkout.invalid/pay/1";
    const ready = { kind: "ready", url, expires_at: 0 } as const;
    set({
      credits: credits({ payment: payment({ method: "card", state: ready }) }),
    });
    expect(target.querySelector("a")?.getAttribute("href")).toBe(url);
    expect(() => click("Continue to Stripe")).toThrow();
  });

  it("offers no way to start with nothing to pay by", () => {
    const base = creditsView(null);
    const can = { ...base.can, add_card: false, connect_wallet: false };
    const { text } = render(PlanPanel, { credits: { ...base, can } });
    expect(text()).toContain("$25 a month");
    expect(text()).not.toContain("Start the plan");
  });

  it("says why a payment failed over the chooser's buttons", () => {
    const failed = {
      kind: "failed",
      error: { kind: "other", message: "No budget" },
      why: "No budget",
    } as const;
    const { target, text, click } = render(PlanPanel, {
      credits: subscribed(null, { payment: payment({ state: failed }) }),
    });
    expect(alert(target)).toEqual([
      "Your $25 payment from Alby Hub didn't go through.",
      "Reason: No budget",
    ]);
    // Picked as it was, to try again or pick another.
    expect(radios(target)[0]).toEqual(["Alby Hub", true]);
    expect(text()).toContain("Pay $25 with Alby Hub");
    click("Cancel");
    expect(sent).toEqual([{ kind: "dismiss_payment" }]);
  });

  it("restarts an ended plan for its price", () => {
    const ended = planView({
      kind: "ended",
      on: DEC_4 - 40 * 86_400,
      free: false,
      comeback: {
        months: 1,
        price: "$25",
        paid_until: DEC_4 + 30 * 86_400,
        breaks_at: DEC_4 + 5 * 86_400,
      },
    });
    const { lines, click } = render(PlanPanel, {
      credits: subscribed(ended),
    });
    expect(lines().slice(0, 3)).toEqual([
      "Your plan ended on Oct 25",
      "You turned off renewal.",
      "Cloud's computer and files will be deleted on or after Dec 9, which " +
        "can't be undone. Your chats won't be deleted.",
    ]);
    click("Restart the plan");
    expect(lines()).toContain(
      "$25 pays for the plan from today until Jan 3, 2027.",
    );
    click("Pay $25 with Alby Hub");
    expect(sent).toEqual([{ kind: "pay_plan", by: { kind: "wallet", id: 1 } }]);
    expect(open).not.toHaveBeenCalled();
  });

  it("retries what is due without a tab, and says it was tried", () => {
    const due = duePlan(DEC_4 - 86_400, { failure });
    const { target, text, click, set } = render(PlanPanel, {
      credits: subscribed(due),
    });
    const said = [
      "Your $25 payment from Alby Hub didn't go through.",
      "Reason: No budget",
      "We've stopped trying by ourselves.",
    ];
    expect(alert(target).slice(0, 3)).toEqual(said);
    click("Retry now");
    expect(sent).toEqual([{ kind: "retry_plan" }]);
    expect(open).not.toHaveBeenCalled();

    // Its payment shows in its place.
    set({ credits: subscribed(due, { payment: payment({}) }) });
    expect(text()).toContain("Charging your wallet…");
    expect(text()).not.toContain("Retry now");

    // Refused, it goes, and the card says it was tried.
    places.tried = true;
    set({ credits: subscribed(due) });
    expect(alert(target).slice(0, 4)).toEqual([...said, "We tried just now."]);
  });

  it("pays what is due by the method picked", () => {
    const due = duePlan(DEC_4 - 86_400, { failure });
    const { target, lines, click } = render(PlanPanel, {
      credits: subscribed(due),
    });
    click("Change");
    expect(lines()).toContain(
      "The payment method you pick pays what is due now, and the months " +
        "after.",
    );
    pick(target, "card");
    click("Continue to Stripe");
    expect(sent).toEqual([{ kind: "pay_plan", by: { kind: "card" } }]);
  });

  it("says a payment under way, while due, without a failure", () => {
    const { lines } = render(PlanPanel, {
      credits: subscribed(duePlan(DEC_4 - 86_400)),
    });
    expect(lines()).toContain("Renews on Dec 3");
    expect(lines()).toContain("Alby Hub is paying $25.");
    expect(lines().join(" ")).not.toContain("didn't go through");
  });

  it("says a paused plan's payment hasn't gone through", () => {
    const due = duePlan(DEC_4 - 3 * 86_400, { paused: true });
    const { target } = render(PlanPanel, { credits: subscribed(due) });
    expect(alert(target)[0]).toBe("Your $25 payment hasn't gone through.");
  });

  it("changes the plan's method, saying it saves", () => {
    const plan = activePlan(DEC_4);
    const { target, text, lines, click, set } = render(PlanPanel, {
      credits: subscribed(plan),
    });
    expect(text()).toContain("Payment method Alby Hub");
    click("Change");
    expect(radios(target)).toEqual([
      ["Alby Hub", true],
      ["Coinos", false],
      ["Visa ending in 4242", false],
      ["Connect a wallet", false],
    ]);
    expect(lines()).toContain(
      "Nothing is charged now. The payment method you pick pays $25 on Dec 4.",
    );

    // The same method changes nothing.
    click("Use Alby Hub");
    expect(sent).toEqual([]);
    expect(target.querySelector("fieldset")).toBeNull();

    click("Change");
    pick(target, "wallet:2");
    click("Use Coinos");
    expect(sent).toEqual([
      { kind: "set_plan_method", by: { kind: "wallet", id: 2 } },
    ]);
    set({ credits: subscribed(plan, { changing: { kind: "plan_method" } }) });
    expect(lines()).toContain("Saving…");
    expect(() => click("Use Coinos")).toThrow();
  });

  it("saves a card on Stripe's page, without one saved", () => {
    const plan = activePlan(DEC_4);
    const { target, click } = render(PlanPanel, {
      credits: subscribed(plan, {
        methods: { ...subscribed(plan).methods, card: null },
      }),
    });
    click("Change");
    pick(target, "new_card");
    click("Continue to Stripe");
    expect(sent).toEqual([{ kind: "set_plan_method", by: { kind: "card" } }]);
    expect(open).toHaveBeenCalledWith("about:blank", "_blank");
  });

  it("turns renewal off and on", () => {
    const { target, lines, set } = render(PlanPanel, {
      credits: subscribed(activePlan(DEC_4)),
    });
    const toggle = () =>
      target.querySelector<HTMLInputElement>("[role=switch]")!;
    expect(lines()).toContain("Alby Hub pays $25 on Dec 4.");
    expect(toggle().checked).toBe(true);
    toggle().click();
    expect(sent).toEqual([{ kind: "set_renewal", renews: false }]);
    // It shows what the core says, not the click.
    expect(toggle().checked).toBe(true);

    set({
      credits: subscribed(activePlan(DEC_4), {
        changing: { kind: "renewal", renews: false },
      }),
    });
    // It holds, keeping focus, while the core changes it.
    expect(toggle().getAttribute("aria-disabled")).toBe("true");
    toggle().click();
    expect(sent).toHaveLength(1);
    set({ credits: subscribed(activePlan(DEC_4, { renews: false })) });
    expect(lines()).toContain(
      "The plan ends on Dec 4. Your chats won't be deleted.",
    );
    toggle().click();
    expect(sent.at(-1)).toEqual({ kind: "set_renewal", renews: true });
    expect(confirmed.asked).toEqual([]);
  });

  it("ends a due plan only once confirmed", async () => {
    const { target } = render(PlanPanel, {
      credits: subscribed(duePlan(DEC_4 - 86_400, { failure })),
    });
    const toggle = target.querySelector<HTMLInputElement>("[role=switch]")!;
    confirmed.answer = false;
    toggle.click();
    await vi.waitFor(() => expect(confirmed.asked).toHaveLength(1));
    expect(sent).toEqual([]);
    confirmed.answer = true;
    toggle.click();
    await vi.waitFor(() =>
      expect(sent).toEqual([{ kind: "set_renewal", renews: false }]),
    );
    expect(confirmed.asked[0]).toMatchObject({ title: "End the plan now?" });
  });

  it("has nothing to renew it with but a method that can't pay", () => {
    const revoked = walletView(1, {
      standing: { kind: "revoked", why: "Revoked" },
      pays: false,
    });
    const { target, lines } = render(PlanPanel, {
      credits: subscribed(activePlan(DEC_4), {
        methods: {
          card: null,
          wallets: [revoked],
          plan: { kind: "wallet", id: 1 },
          top_up: null,
        },
      }),
    });
    expect(lines()).toContain("Paid until Dec 4");
    expect(lines()).toContain("The connection was revoked");
    expect(
      target.querySelector<HTMLInputElement>("[role=switch]")?.disabled,
    ).toBe(true);
  });

  it("shows a plan Apple renews, which only Apple's subscriptions change", () => {
    const plan = { ...activePlan(DEC_4), apple: "renews" };
    const { target, lines, control } = render(PlanPanel, {
      credits: subscribed(plan as CreditsView["plan"], {
        methods: { card: VISA, wallets: [], plan: null, top_up: null },
      }),
    });
    expect(lines()).toContain("Renews on Dec 4");
    expect(lines()).toContain("App Store");
    expect(lines()).toContain("Renews through the App Store.");
    expect(target.querySelector("[role=switch]")).toBeNull();
    expect(() => control("Change")).toThrow();
    expect(() => control("Choose")).toThrow();
    const manage = control("Manage") as HTMLAnchorElement;
    expect(manage.href).toBe("https://apps.apple.com/account/subscriptions");
    expect(manage.target).toBe("_blank");
  });

  it(
    "says Apple retries its charge, with Apple's subscriptions and no " +
      "Retry now",
    () => {
      const plan = {
        ...planView({
          kind: "retrying",
          since: DEC_4 - 3 * 86_400,
          breaks_at: DEC_4 + 42 * 86_400,
        }),
        apple: "retrying",
      };
      const { target, control } = render(PlanPanel, {
        credits: subscribed(plan as CreditsView["plan"]),
      });
      expect(alert(target)[0]).toBe("The App Store couldn't renew your plan.");
      expect(() => control("Retry now")).toThrow();
      expect((control("Manage") as HTMLAnchorElement).href).toBe(
        "https://apps.apple.com/account/subscriptions",
      );
      expect(target.querySelector("[role=switch]")).toBeNull();
    },
  );

  it("with Apple's renewal off, lets a card or wallet renew it after", () => {
    const plan = { ...activePlan(DEC_4, { renews: false }), apple: "ends" };
    const { target, lines, control } = render(PlanPanel, {
      credits: subscribed(plan as CreditsView["plan"]),
    });
    expect(lines()).toContain(
      "Turn renewal back on in your App Store subscriptions.",
    );
    control("Manage");
    const toggle = target.querySelector<HTMLInputElement>("[role=switch]")!;
    toggle.click();
    expect(sent).toEqual([{ kind: "set_renewal", renews: true }]);
  });

  it("says to update for a plan it can't read", () => {
    const { lines } = render(PlanPanel, {
      credits: subscribed(planView({ kind: "unknown" })),
    });
    expect(lines()).toEqual(["Update lexe.bot to see the plan."]);
  });
});
