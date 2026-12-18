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

  it("says the wallet is charged, and that the person can leave", () => {
    const { lines, set } = render(PaymentPanel, { payment: payment() });
    expect(lines()).toEqual([
      "Charging your wallet…",
      "Your wallet may take a few minutes to respond. You can leave, and the " +
        "charge goes on while you're away.",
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
      "lexe.bot's server didn't respond, so this charge may or may not have " +
      "gone through. Checking again never charges twice.";
    expect(lines()).toEqual([line]);
    set({ payment: unconfirmed(true) });
    expect(lines()).toEqual([
      line,
      "This message stays until lexe.bot can check your credit again.",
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
      "Pay this invoice from any Lightning wallet.",
      "25,000 sats ($25)",
      "Expires in 10:00",
      "or",
    ]);
    vi.advanceTimersByTime(61_000);
    flushSync();
    expect(lines()).toContain("Expires in 8:59");

    // Opening it in a wallet is the filled button.
    const open = control("Continue in your wallet");
    expect(open.getAttribute("href")).toBe(`lightning:${INVOICE}`);
    expect(open.classList).not.toContain("secondary");
    expect(control("Copy invoice").classList).toContain("secondary");
    click("Copy invoice");
    expect(copied).toEqual([INVOICE]);
    click("Close");
    expect(sent).toEqual([{ kind: "dismiss_payment" }]);
  });

  it("asks for a new invoice once one expired, as its caller does", () => {
    const again = vi.fn();
    const { lines, click } = render(PaymentPanel, {
      payment: payment({ method: "invoice", state: { kind: "expired" } }),
      onagain: again,
    });
    expect(lines()).toEqual(["This invoice expired unpaid."]);
    click("New invoice");
    click("Close");
    expect(again).toHaveBeenCalledTimes(1);
    expect(sent).toEqual([{ kind: "dismiss_payment" }]);
  });

  it("offers to try again only where its caller can", () => {
    const error = { kind: "other", message: "The portal failed" } as const;
    const portal = { kind: "failed", error } as const;
    const { lines, control, set } = render(PaymentPanel, {
      portal,
      onagain: undefined as (() => void) | undefined,
    });
    expect(lines()).toEqual(["The portal failed"]);
    expect(() => control("Try again")).toThrow();
    const again = vi.fn();
    set({ onagain: again });
    control("Try again").click();
    expect(again).toHaveBeenCalled();
  });

  it("hands its buttons to its caller", () => {
    const oncheck = vi.fn();
    const ondismiss = vi.fn();
    const { click } = render(PaymentPanel, {
      payment: payment({ state: { kind: "unconfirmed", cant_check: false } }),
      oncheck,
      ondismiss,
    });
    click("Check again");
    click("Close");
    expect(oncheck).toHaveBeenCalled();
    expect(ondismiss).toHaveBeenCalled();
    expect(sent).toEqual([]);
  });
});
