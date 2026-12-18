// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  CreditsView,
  PlanView,
} from "../../wasm/lexe_bot_wasm.js";
import { router } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { activePlan, creditsView, VISA } from "../test/credits";
import { render } from "../test/mount.svelte";
import Sidebar from "./Sidebar.svelte";

const account = {
  number: "1234 567 894",
  email: null,
  sync: { state: { kind: "live" } },
  file_cache: "mb100",
  model_consent: true,
} as unknown as AccountView;

/** Dec 4, noon UTC: the same day everywhere. */
const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;

const comped: PlanView = activePlan(DEC_4, { free: true });

/** Noon UTC on `day` of `month` (10 for November) of 2026, in unix ms. */
const noon = (month: number, day: number) => Date.UTC(2026, month, day, 12);

/** The sidebar at `now` (unix ms), with `plan`, and no method but as said. */
function sidebar(
  now: number,
  plan: PlanView,
  methods: Partial<CreditsView["methods"]> = {},
) {
  vi.setSystemTime(now);
  views.homes = [];
  views.credits = creditsView(null, {
    plan,
    methods: { card: null, wallets: [], plan: null, top_up: null, ...methods },
  });
  return render(Sidebar, {
    account,
    current: null,
    page: "chat",
    onnavigate: () => {},
  });
}

describe("the end of a plan Lexe gave, by the credit line", () => {
  beforeEach(() => vi.useFakeTimers({ toFake: ["Date"] }));
  afterEach(() => vi.useRealTimers());

  it("says so in its last days, and leads to the credit page", () => {
    const ending =
      "Your free plan ends Dec 4. Add a payment method to keep the plan.";
    const { target, click } = sidebar(noon(11, 1), comped);
    const line = target.querySelector(".ending");
    expect(line?.textContent?.trim()).toBe(ending);
    expect(line?.nextElementSibling?.textContent?.trim()).toBe(
      "17,345 credits",
    );
    click(ending);
    expect(router.path).toBe("/credits");
  });

  it("says nothing before them, or of a plan something pays for", () => {
    const quiet = (
      now: number,
      plan: PlanView,
      methods: Partial<CreditsView["methods"]> = {},
    ) =>
      expect(
        sidebar(now, plan, methods).target.querySelector(".ending"),
      ).toBeNull();
    quiet(noon(10, 26), comped);
    // A card picked for the plan renews it.
    quiet(noon(11, 1), comped, { card: VISA, plan: { kind: "card" } });
    quiet(noon(11, 1), activePlan(DEC_4));
  });
});
