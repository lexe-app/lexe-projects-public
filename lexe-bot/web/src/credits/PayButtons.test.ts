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
};

function credits(can: Partial<CreditsView["can"]>, plan = active): CreditsView {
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
    connect: null,
    can: {
      plan: "manage",
      plan_by: [],
      top_up_by: [],
      connect_wallet: true,
      ...can,
    },
    offer: {
      plan_price: "$25",
      allowance: "5,000 credits",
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

  it("says credits wait for the plan, with no way to pay", () => {
    const { lines } = render(CreditsCard, { credits: credits({}) });
    expect(lines()).toContain(
      "Credits can be added and spent while the plan is active.",
    );
  });
});
