// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CreditsView, PlanView } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import CreditsCard from "./CreditsCard.svelte";
import PlanCard from "./PlanCard.svelte";

const sent = vi.hoisted(() => [] as unknown[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
  views: { resumeRefused: false },
}));
vi.mock("../lib/client", () => ({
  dollarWords: (cents: number) => `$${cents / 100}`,
  topUpCreditWords: (cents: number) => `${cents * 10} credits`,
  qrCode: () => null,
}));

const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;
/** The clock the tests hold: the day before `DEC_4`. */
const NOW = Date.UTC(2026, 11, 3, 12);

const active: PlanView = {
  name: "lexe.bot",
  state: "active",
  paid_until: DEC_4,
  renews_by: "card",
  renewal: null,
  method: "card",
  allowance: null,
  comeback: null,
  standing: {
    kind: "active",
    until: DEC_4,
    renews: true,
    free: false,
    breaks_at: null,
  },
};

function credits(
  can: Partial<CreditsView["can"]>,
  plan: PlanView | null = active,
): CreditsView {
  return {
    balance_micro: 0,
    balance: "0 credits",
    spendable: "5,000 credits",
    spendable_from: null,
    out_of_credit: false,
    why_out: null,
    why_out_message: null,
    plan,
    wallet: null,
    methods: { card: null, wallets: [], plan: null, top_up: null },
    connect: null,
    can: {
      plan: "manage",
      plan_by: [],
      top_up_by: [],
      connect_wallet: true,
      add_card: false,
      invoice: false,
      ...can,
    },
    offer: {
      plan_price: "$25",
      allowance: "5,000 credits",
      weekly: "5,000 subscription credits",
      top_up_min_cents: 1000,
      top_up_min: "$10",
      top_up_default_cents: 2500,
      top_up_default: "$25",
      top_up_max_cents: 100000,
      top_up_max: "$1,000",
      lexe_read_only: false,
      plan_free_months: 0,
      search_price: null,
    },
    payment: null,
    portal: null,
    changing: null,
  };
}

describe("paying by card, wallet or invoice", () => {
  let open: ReturnType<typeof vi.spyOn>;
  beforeEach(() => {
    sent.length = 0;
    open = vi.spyOn(window, "open").mockImplementation(() => null);
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
  });
  afterEach(() => vi.useRealTimers());

  it("offers the plan by each way it may be paid", () => {
    const { lines, click } = render(PlanCard, {
      credits: credits({ plan: "manage", plan_by: ["wallet"] }),
    });
    expect(lines()).toContain(
      "Nothing is charged now. The wallet pays for each month from Dec 4, " +
        "and the renewal on Stripe ends.",
    );
    click("Renew from wallet instead");
    expect(open).not.toHaveBeenCalled();
    click("Manage on Stripe");
    expect(open).toHaveBeenCalledTimes(1);
    expect(sent).toEqual([
      { kind: "plan_checkout", method: "wallet" },
      { kind: "open_portal" },
    ]);
  });

  it("offers the plan to start, filling its first button alone", () => {
    const both: CreditsView["can"]["plan_by"] = ["card", "wallet"];
    const { target, lines, set } = render(PlanCard, {
      credits: credits({ plan: "start", plan_by: both }, null),
    });
    /** Each button's label, and whether it is filled. */
    const buttons = () =>
      [...target.querySelectorAll("button")].map((button) => [
        button.textContent?.trim(),
        !button.classList.contains("secondary"),
      ]);
    expect(lines()).toEqual(["$25 a month", "Cancel any time."]);
    expect(
      [...target.querySelectorAll("li")].map((li) => li.textContent?.trim()),
    ).toEqual([
      "Your own cloud computer, storage included",
      "5,000 credits to use each week",
    ]);
    expect(buttons()).toEqual([
      ["Start the plan", true],
      ["Start the plan from wallet", false],
    ]);

    // A broken plan says when it ended, before the offer.
    const broken: PlanView = { ...active, state: "broken", renews_by: null };
    set({ credits: credits({ plan: "start", plan_by: both }, broken) });
    expect(lines()).toEqual([
      "The plan ended on Dec 4.",
      "$25 a month",
      "Cancel any time.",
    ]);
    expect(buttons()[0]).toEqual(["Start the plan", true]);

    // Without an offer, no button is filled.
    const lapsed: PlanView = {
      ...active,
      state: "lapsed",
      renews_by: null,
      comeback: { months: 2, price: "$50", paid_until: DEC_4, breaks_at: 0 },
    };
    set({ credits: credits({ plan: "come_back", plan_by: both }, lapsed) });
    expect(target.querySelector("li")).toBeNull();
    expect(buttons()).toEqual([
      ["Pay $50", false],
      ["Pay $50 from wallet", false],
    ]);
    set({ credits: credits({ plan: "manage", plan_by: ["wallet"] }) });
    expect(buttons()).toEqual([
      ["Manage on Stripe", false],
      ["Renew from wallet instead", false],
    ]);
  });

  it("says the wallet renews the plan", () => {
    const renews = { ...active, renews_by: "wallet" as const };
    const { lines, click } = render(PlanCard, {
      credits: credits({ plan: "add_card", plan_by: ["card"] }, renews),
    });
    expect(lines()[0]).toBe("Renews on Dec 4 from your wallet");
    click("Renew by card instead");
    expect(sent).toEqual([{ kind: "plan_checkout", method: "card" }]);
  });

  it("tops up by each way it may be paid", () => {
    const { target, control, click } = render(CreditsCard, {
      credits: credits({ top_up_by: ["card", "wallet", "invoice"] }),
    });
    click("Add credits");
    expect(control("Pay $25")).toBeTruthy();
    const press = (name: string) => {
      click("Add credits");
      const button = control(name) as HTMLButtonElement;
      button.form!.requestSubmit(button);
      flushSync();
    };
    click("Cancel");
    press("Pay from wallet");
    press("Pay a Lightning invoice");
    expect(open).not.toHaveBeenCalled();
    press("Pay $25");
    expect(open).toHaveBeenCalledTimes(1);
    expect(sent).toEqual([
      { kind: "top_up", cents: 2500, method: "wallet" },
      { kind: "top_up", cents: 2500, method: "invoice" },
      { kind: "top_up", cents: 2500, method: "card" },
    ]);
    expect(target.querySelector("form")).toBeNull();
  });

  it("tops up without a card, by the ways there are", () => {
    const { text, click } = render(CreditsCard, {
      credits: credits({ top_up_by: ["invoice"] }),
    });
    click("Add credits");
    expect(text()).toContain("Pay a Lightning invoice");
    expect(text()).not.toContain("Pay $25");
  });

  it("says what credits are for, and leads to the plan they need", () => {
    const none = credits({ plan: "start", plan_by: ["card"] }, null);
    const plan = render(PlanCard, { credits: none });
    const { text, click } = render(CreditsCard, { credits: none });
    expect(text()).toContain(
      "Credits are used to pay for chatting and your cloud computer. " +
        "Start a plan to get credits.",
    );

    const card = plan.target.querySelector("section");
    if (!card) throw new Error("No plan");
    card.scrollIntoView = vi.fn();
    card.animate = vi.fn();
    click("Start a plan");
    expect(card.scrollIntoView).toHaveBeenCalledOnce();
    expect(card.animate).toHaveBeenCalledOnce();
    expect(document.activeElement?.id).toBe("plan-title");
    expect(sent).toEqual([]);
  });
});
