// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PaymentView } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import PaymentPanel from "./PaymentPanel.svelte";

const sent = vi.hoisted(() => [] as unknown[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
}));
vi.mock("../lib/client", () => ({
  endWallet: null,
  qrCode: () => ({ size: 1, dark: [true] }),
}));
const copied = vi.hoisted(() => [] as string[]);
vi.mock("../ui/clipboard", () => ({
  copyWithToast: async (text: string) => {
    copied.push(text);
  },
}));

const INVOICE = "lnbc250u1pmadeup";

/** Each of `target`'s links and buttons: its name, then its kinds. */
const controls = (target: HTMLElement) =>
  [...target.querySelectorAll("a, button")].map((e) => [
    e.textContent?.trim(),
    ...["button", "wide", "secondary", "ghost", "sm"].filter((kind) =>
      e.classList.contains(kind),
    ),
  ]);

function payment(change: Partial<PaymentView> = {}): PaymentView {
  return {
    purpose: "top_up",
    method: "wallet",
    price: "$25",
    months: null,
    buys: "25,000 credits",
    sats: null,
    state: { kind: "charging" },
    wallet: null,
    ...change,
  };
}

describe("a payment's panel", () => {
  beforeEach(() => {
    sent.length = 0;
    copied.length = 0;
  });
  afterEach(() => vi.useRealTimers());

  it("says the wallet is charged", () => {
    const { lines, set } = render(PaymentPanel, { payment: payment() });
    expect(lines()).toEqual([
      "Charging your wallet…",
      "This updates when the wallet answers.",
    ]);
    set({ payment: payment({ sats: 25_000 }) });
    expect(lines()).toContain("25,000 sats");
  });

  it("waits for a payment on Stripe's page, to check it or cancel", () => {
    const url = "https://checkout.invalid/pay/1";
    const ready = { kind: "ready", url, expires_at: 0 } as const;
    const card = (change: Partial<PaymentView> = {}) =>
      payment({ method: "card", state: ready, ...change });
    const { target, lines, control, click, set } = render(PaymentPanel, {
      payment: card({ purpose: "plan", months: 1 }),
    });
    /** Its link across the panel, over the wait and what may be done. */
    const waits = (link: string) => {
      expect(controls(target)).toEqual([
        [link, "button", "wide"],
        ["Check for updates", "secondary", "sm"],
        ["Cancel", "ghost", "sm"],
      ]);
      expect(control(link).getAttribute("href")).toBe(url);
      expect(target.querySelector(".busy .spinner")).not.toBeNull();
      expect(lines()).toEqual(["Waiting for Stripe…"]);
    };
    waits("Continue on Stripe");
    click("Check for updates");
    click("Cancel");
    expect(sent).toEqual([
      { kind: "check_payment" },
      { kind: "dismiss_payment" },
    ]);

    // A top-up waits the same, and a card saved alone.
    set({ payment: card() });
    waits("Continue on Stripe");
    set({ payment: card({ purpose: "plan", price: null }) });
    waits("Add the card on Stripe");
  });

  it("opens the portal's page, to close", () => {
    const url = "https://portal.invalid/";
    const { target, lines, control, click } = render(PaymentPanel, {
      portal: { kind: "ready", url },
    });
    expect(controls(target)).toEqual([
      ["Manage on Stripe", "button"],
      ["Close", "ghost", "sm"],
    ]);
    expect(control("Manage on Stripe").getAttribute("href")).toBe(url);
    expect(lines()).toEqual([]);
    click("Close");
    expect(sent).toEqual([{ kind: "dismiss_payment" }]);
  });

  it("checks a charge with no answer again, or closes it", () => {
    const unconfirmed = (cant_check: boolean) =>
      payment({ state: { kind: "unconfirmed", cant_check } });
    const { lines, click, set } = render(PaymentPanel, {
      payment: unconfirmed(false),
    });
    const line =
      "lexe.bot didn't answer, so this charge may or may not have gone " +
      "through. Checking again never charges twice.";
    expect(lines()).toEqual([line]);
    set({ payment: unconfirmed(true) });
    expect(lines()).toEqual([
      line,
      "This stays until your credit can be read again.",
    ]);
    click("Check again");
    click("Close");
    expect(sent).toEqual([
      { kind: "check_payment" },
      { kind: "dismiss_payment" },
    ]);
  });

  it("shows an invoice to pay, counting down", () => {
    vi.useFakeTimers();
    const expires_at = Math.floor(Date.now() / 1000) + 600;
    const invoice = {
      kind: "invoice",
      invoice: INVOICE,
      sats: 25_000,
      expires_at,
    };
    const { target, lines, control, click } = render(PaymentPanel, {
      payment: payment({ method: "invoice", state: invoice } as never),
    });
    expect(target.querySelector("svg[role=img]")).not.toBeNull();
    expect(lines()).toEqual([
      "25,000 sats ($25)",
      "Pay this from any Lightning wallet.",
      "Expires in 10:00",
    ]);
    vi.advanceTimersByTime(61_000);
    flushSync();
    expect(lines()).toContain("Expires in 8:59");

    // Opening it in a wallet is the filled button.
    const open = control("Open in wallet");
    expect(open.getAttribute("href")).toBe(`lightning:${INVOICE}`);
    expect(open.classList).not.toContain("secondary");
    expect(control("Copy invoice").classList).toContain("secondary");
    click("Copy invoice");
    expect(copied).toEqual([INVOICE]);
    click("Close");
    expect(sent).toEqual([{ kind: "dismiss_payment" }]);
  });

  it("asks for a new invoice once one expired", async () => {
    const { pay } = await import("./payment");
    pay({ kind: "top_up", cents: 2500, method: "invoice" });
    sent.length = 0;
    const { lines, click } = render(PaymentPanel, {
      payment: payment({ method: "invoice", state: { kind: "expired" } }),
    });
    expect(lines()).toEqual(["This invoice expired unpaid."]);
    click("New invoice");
    click("Close");
    expect(sent).toEqual([
      { kind: "top_up", cents: 2500, method: "invoice" },
      { kind: "dismiss_payment" },
    ]);
  });

  it("tries a plan's failed charge again, from the wallet", () => {
    const error = { kind: "other", message: "The wallet has too little" };
    const failed = payment({
      purpose: "plan",
      state: { kind: "failed", error },
    } as never);
    const { lines, click } = render(PaymentPanel, { payment: failed });
    expect(lines()).toEqual(["The wallet has too little"]);
    click("Try again");
    expect(sent).toEqual([{ kind: "plan_checkout", method: "wallet" }]);
  });
});
