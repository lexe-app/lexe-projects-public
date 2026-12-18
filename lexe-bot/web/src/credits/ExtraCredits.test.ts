// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CreditsView, PaymentView } from "../../wasm/lexe_bot_wasm.js";
import {
  activePlan,
  creditsView,
  duePlan,
  VISA,
  walletView,
} from "../test/credits";
import { render } from "../test/mount.svelte";
import ExtraCredits from "./ExtraCredits.svelte";
import { forgetPlaces } from "./places.svelte";

const sent = vi.hoisted(() => [] as unknown[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
  onAccountGone: () => () => {},
}));
vi.mock("../lib/client", () => ({
  dollarWords: (cents: number) => `$${cents / 100}`,
  topUpCreditWords: (cents: number) => `${cents * 10} credits`,
  qrCode: () => ({ size: 1, dark: [true] }),
  endWallet: null,
}));

const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;

/** An active plan, paid by Alby Hub, with a Visa, and invoices taken. */
function credits(change: Partial<CreditsView> = {}): CreditsView {
  const base = creditsView(null, {
    plan: activePlan(DEC_4),
    methods: {
      card: VISA,
      wallets: [walletView(1)],
      plan: { kind: "wallet", id: 1 },
      top_up: null,
    },
  });
  return {
    ...base,
    can: { ...base.can, add_card: false, connect_wallet: true, invoice: true },
    ...change,
  };
}

/** Each radio's name, and whether it is picked. */
const radios = (target: HTMLElement) =>
  [...target.querySelectorAll<HTMLInputElement>("input[type=radio]")].map(
    (radio) => [
      radio.closest("label")?.querySelector(".name")?.textContent?.trim(),
      radio.checked,
    ],
  );

function pick(target: HTMLElement, key: string) {
  const radio = target.querySelector<HTMLInputElement>(`input[value="${key}"]`);
  if (!radio) throw new Error(`No radio ${key}`);
  radio.checked = true;
  radio.dispatchEvent(new Event("change", { bubbles: true }));
  flushSync();
}

describe("extra credits", () => {
  let open: ReturnType<typeof vi.spyOn>;
  beforeEach(() => {
    forgetPlaces();
    sent.length = 0;
    open = vi.spyOn(window, "open").mockImplementation(() => null);
  });

  it("buys an amount by the way picked", () => {
    const { target, lines, control, click, fill } = render(ExtraCredits, {
      credits: credits(),
    });
    expect(lines()).toEqual([
      "12,345 credits",
      "Extra credits are used once this week's credits run out, and never " +
        "expire.",
    ]);
    click("Buy extra credits");
    const amount = target.querySelector<HTMLInputElement>(
      "input[inputmode=decimal]",
    );
    expect(amount?.value).toBe("25");
    expect(lines()).toContain("From $10 to $1,000");
    expect(lines()).toContain("25000 credits");
    // The plan's method first, then the card, then a wallet or an invoice.
    expect(radios(target)).toEqual([
      ["Alby Hub", true],
      ["Visa ending in 4242", false],
      ["Connect a wallet", false],
      ["Pay an invoice", false],
    ]);

    fill("input[inputmode=decimal]", "30");
    expect(control("Pay $30 with Alby Hub")).toBeTruthy();
    click("Pay $30 with Alby Hub");
    expect(sent).toEqual([
      { kind: "buy_credits", cents: 3000, by: { kind: "wallet", id: 1 } },
    ]);
    expect(open).not.toHaveBeenCalled();
  });

  it("names each way's button, and opens Stripe's page for the card", () => {
    const { target, control, click } = render(ExtraCredits, {
      credits: credits(),
    });
    click("Buy extra credits");
    pick(target, "invoice");
    expect(control("Show the invoice")).toBeTruthy();
    pick(target, "card");
    click("Continue to Stripe");
    expect(sent).toEqual([
      { kind: "buy_credits", cents: 2500, by: { kind: "card" } },
    ]);
    expect(open).toHaveBeenCalledWith("about:blank", "_blank");
  });

  it("buys nothing out of the offer's range", () => {
    const { target, lines, control, fill } = render(ExtraCredits, {
      credits: credits(),
    });
    control("Buy extra credits").click();
    flushSync();
    fill("input[inputmode=decimal]", "5");
    const button = control("Pay with Alby Hub") as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    expect(
      target
        .querySelector("input[inputmode=decimal]")
        ?.getAttribute("aria-invalid"),
    ).toBe("true");
    expect(lines()).not.toContain("5000 credits");
    button.click();
    expect(sent).toEqual([]);
  });

  it("starts from the method picked for them last", () => {
    const base = credits();
    const { target, click } = render(ExtraCredits, {
      credits: {
        ...base,
        methods: { ...base.methods, top_up: { kind: "card" } },
      },
    });
    click("Buy extra credits");
    expect(radios(target)[1]).toEqual(["Visa ending in 4242", true]);
  });

  it("shows a payment for them in place, its amount held", () => {
    const payment: PaymentView = {
      purpose: "top_up",
      method: "invoice",
      price: "$40",
      months: null,
      buys: "40,000 credits",
      sats: null,
      state: { kind: "expired" },
      wallet: null,
    };
    const { target, lines, click } = render(ExtraCredits, {
      credits: credits({ payment }),
    });
    // Open for it, with its amount, as after a reload.
    const amount = target.querySelector<HTMLInputElement>(
      "input[inputmode=decimal]",
    );
    expect(amount?.value).toBe("40");
    expect(amount?.readOnly).toBe(true);
    expect(lines()).toContain("This invoice expired unpaid.");
    expect(radios(target).find(([, on]) => on)).toEqual([
      "Pay an invoice",
      true,
    ]);
    click("Close");
    expect(sent).toEqual([{ kind: "dismiss_payment" }]);
  });

  it("closes, forgetting the amount", () => {
    const { text, click, fill, target } = render(ExtraCredits, {
      credits: credits(),
    });
    click("Buy extra credits");
    fill("input[inputmode=decimal]", "70");
    click("Cancel");
    expect(text()).not.toContain("Amount");
    click("Buy extra credits");
    expect(
      target.querySelector<HTMLInputElement>("input[inputmode=decimal]")?.value,
    ).toBe("25");
    expect(sent).toEqual([]);
  });

  it("only says those left while the plan can't spend them", () => {
    const paused = credits({
      plan: duePlan(DEC_4, { paused: true }),
    });
    const { lines, text } = render(ExtraCredits, { credits: paused });
    expect(lines()).toEqual([
      "12,345 credits",
      "Extra credits are kept, and work again once the plan is paid.",
    ]);
    expect(text()).not.toContain("Buy extra credits");
  });

  it("shows nothing with none left and none to buy", () => {
    const { target } = render(ExtraCredits, {
      credits: credits({ plan: null, balance_micro: 0 }),
    });
    expect(target.querySelector("section")).toBeNull();
  });
});
