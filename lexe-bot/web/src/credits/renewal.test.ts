// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Client,
  CreditsView,
  PlanView,
  Update,
} from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import PlanCard from "./PlanCard.svelte";

const confirmDialog = vi.hoisted(() =>
  vi.fn(
    async (_: { title: string; body?: string; confirmLabel: string }) => true,
  ),
);
vi.mock("../ui/confirm", () => ({ confirmDialog }));

const sent: Record<string, unknown>[] = [];
let update: (update: Update) => void = () => {};
connect({
  subscribe: (apply: typeof update) => {
    update = apply;
  },
  dispatch: (intent: Record<string, unknown>) => sent.push(intent),
} as unknown as Client);
afterEach(() => {
  sent.length = 0;
  confirmDialog.mockClear();
});

const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;
/** The clock the tests hold: the day before `DEC_4`. */
const NOW = Date.UTC(2026, 11, 3, 12);

function credits(renewal: PlanView["renewal"]): CreditsView {
  return {
    plan: {
      name: "lexe.bot",
      state: "active",
      paid_until: DEC_4,
      renews_by: renewal === "renews" ? "card" : null,
      renewal,
      method: "card",
      allowance: null,
      comeback: null,
    },
    can: { plan: "manage", plan_by: [], top_up_by: [], connect_wallet: false },
    offer: { plan_price: "$25", allowance: "5,000 credits" },
    payment: null,
    portal: null,
  } as unknown as CreditsView;
}

/** Until what the card sent has reached the client. */
const settled = () => new Promise((resolve) => setTimeout(resolve));

describe("the plan card's renewal", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
  });
  afterEach(() => vi.useRealTimers());

  it("stops, once confirmed in one sentence", async () => {
    const { lines, click } = render(PlanCard, { credits: credits("renews") });
    expect(lines()[0]).toBe("Renews on Dec 4");
    click("Stop renewal");
    await settled();
    expect(confirmDialog).toHaveBeenCalledWith({
      title: "Stop renewal?",
      body: "The plan runs until Dec 4, then ends.",
      confirmLabel: "Stop renewal",
      danger: false,
    });
    expect(sent).toEqual([{ kind: "set_renewal", renews: false }]);
  });

  it("stays on unless the dialog says so", async () => {
    confirmDialog.mockResolvedValueOnce(false);
    const { click } = render(PlanCard, { credits: credits("renews") });
    click("Stop renewal");
    await settled();
    expect(sent).toEqual([]);
  });

  it("resumes at once", () => {
    const { lines, click } = render(PlanCard, { credits: credits("ends") });
    expect(lines()[0]).toBe("Ends on Dec 4");
    click("Resume renewal");
    expect(confirmDialog).not.toHaveBeenCalled();
    expect(sent).toEqual([{ kind: "set_renewal", renews: true }]);
  });

  it("points to the checkout where nothing can resume it", () => {
    const { text, set } = render(PlanCard, { credits: credits("ends") });
    const message = "Nothing can renew this plan; check out to pay";
    update({ kind: "error", error: { kind: "nothing_to_resume", message } });
    flushSync();
    expect(text()).toContain(
      "Nothing can renew the plan now. To keep it, set up a way to pay below.",
    );
    expect(text()).not.toContain(message);
    expect(text()).not.toContain("Resume renewal");
    // Renewing again, by a checkout, the card says so no more.
    set({ credits: credits("renews") });
    expect(text()).not.toContain("Nothing can renew the plan now.");
  });

  it("offers to resume it again once a refusal's cause has passed", () => {
    const { text, set } = render(PlanCard, { credits: credits("ends") });
    const message = "Nothing can renew this plan; check out to pay";
    update({ kind: "error", error: { kind: "nothing_to_resume", message } });
    flushSync();
    // Read again with no renewal; it renews by a checkout, then is stopped.
    set({ credits: credits(null) });
    expect(text()).toContain("Nothing can renew the plan now.");
    set({ credits: credits("renews") });
    set({ credits: credits("ends") });
    expect(text()).not.toContain("Nothing can renew the plan now.");
    expect(text()).toContain("Resume renewal");
  });
});
