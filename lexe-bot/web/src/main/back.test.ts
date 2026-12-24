// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type {
  AccountView,
  Client,
  PayMethod,
  PaymentState,
} from "../../wasm/lexe_bot_wasm.js";
import { connect, views } from "../lib/views.svelte";
import Main from "../main/Main.svelte";
import { creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";

const sent: { kind: string }[] = [];
connect({
  subscribe() {},
  dispatch: (intent: { kind: string }) => sent.push(intent),
} as unknown as Client);

const account = {
  number: "1234 567 894",
  email: null,
  email_refused: false,
  changing_password: false,
  deletion: null,
  sync: { state: { kind: "live" } },
  file_cache: "mb100",
  model_consent: true,
} as AccountView;

/** A payment for the plan by `method`, as `state`. */
const paying = (method: PayMethod, state: PaymentState) => ({
  payment: {
    purpose: "plan" as const,
    method,
    price: "$25",
    months: 1,
    buys: null,
    sats: null,
    state,
    wallet: null,
  },
});

describe("coming back to the app", () => {
  it("checks a page on Stripe, or the credit while out of it", () => {
    const ready = { kind: "ready", url: "https://pay", expires_at: 0 } as const;
    const unsure = { kind: "unconfirmed", cant_check: false } as const;
    const cases = [
      ["in credit", creditsView(null), false],
      ["on Stripe", creditsView(null, paying("card", ready)), true],
      ["out of credit", creditsView("no_plan"), true],
      [
        "a charge unconfirmed",
        creditsView("no_plan", paying("wallet", unsure)),
        false,
      ],
      ["unread", null, false],
    ] as const;
    render(Main, { route: { page: "settings", section: null }, account });
    for (const [what, credits, checks] of cases) {
      views.credits = credits;
      sent.length = 0;
      window.dispatchEvent(new Event("focus"));
      const checked = sent.some((intent) => intent.kind === "check_payment");
      expect(checked, what).toBe(checks);
    }
  });
});
