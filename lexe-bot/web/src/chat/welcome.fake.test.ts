// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario, Intent } from "../../wasm/lexe_bot_wasm.js";
import type { Route } from "../lib/router.svelte";
import { startFake } from "../test/fake";

const until = (check: () => void, timeout = 10_000) =>
  vi.waitFor(check, { timeout, interval: 10 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * The fake in `scenario`, signed in on a new chat's page, once its credit
 * is read, with Stripe's and wallets' pages opened in a blank tab that
 * records them, and the intents sent from then on.
 */
async function start(scenario: FakeScenario) {
  vi.resetModules();
  const opened: string[] = [];
  const tab = { opener: null, closed: false, location: {}, close: vi.fn() };
  Object.defineProperty(tab.location, "href", {
    set: (url: string) => opened.push(url),
  });
  vi.spyOn(window, "open").mockImplementation(() => tab as unknown as Window);
  const { views, dispatch } = await startFake(scenario);
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("../main/Main.svelte")).default;
  const { toasts } = await import("../ui/toast.svelte");
  await until(() => expect(views.credits).not.toBeNull());
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");
  const account = session.account;

  const target = document.body.appendChild(document.createElement("div"));
  const route = { page: "chat", chat: null } as const;
  let shown = mount(Main, { target, props: { route, account } });
  unmountApp = () => unmount(shown);
  flushSync();
  /** Shows the page of `route`, in place of the one shown. */
  const show = (route: Route) => {
    unmount(shown);
    shown = mount(Main, { target, props: { route, account } });
    flushSync();
  };
  const intents = vi.spyOn(Client.prototype, "dispatch");
  /** The intents sent, of `kind`. */
  const sent = (kind: Intent["kind"]) =>
    intents.mock.calls
      .map(([intent]) => intent as Intent)
      .filter((intent) => intent.kind === kind);

  const page = () => target.querySelector(".chat-page")!;
  const control = (name: string) =>
    [...target.querySelectorAll<HTMLElement>("button, a")].find(
      (e) => words(e) === name,
    );
  /** The cloud home's row in the sidebar, pill and all. */
  const cloud = () =>
    [...target.querySelectorAll(".home")].find((row) =>
      words(row)?.startsWith("Cloud"),
    );
  /** The words of each toast said, as the app's toaster would show them. */
  const said = () => toasts.map((toast) => toast.message);
  /** The chooser's radio of `name`, picked as a click picks it. */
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
  /** The label of the model picker it starts, naming the model shown. */
  const picker = (label: string) =>
    target
      .querySelector(`[aria-label^="${label}: "]`)
      ?.getAttribute("aria-label");
  /** Picks the model named `name` in the composer's picker. */
  const choose = async (name: string) => {
    page()
      .querySelector<HTMLElement>(".composer [aria-label^='Model: ']")!
      .click();
    flushSync();
    const row = () =>
      [...document.querySelectorAll<HTMLElement>("[role=menuitemradio]")].find(
        (r) => words(r.querySelector(".name")) === name,
      );
    await until(() => expect(row()).toBeDefined());
    row()!.click();
    flushSync();
  };
  return {
    views,
    dispatch,
    sent,
    show,
    said,
    pick,
    picker,
    choose,
    page,
    control,
    cloud,
    opened,
    tab,
    flushSync,
  };
}

describe("a new chat's page, on the fake", () => {
  it("is the plan, without a plan", { timeout: 30_000 }, async () => {
    const { page, control, cloud } = await start("plan_none");
    const heading = page().querySelector("h2");
    expect(words(heading)).toBe("Start your plan");
    // The credit page's panel, named by the heading, its offer the core's,
    // with a month free.
    const panel = page().querySelector("section.plan");
    expect(panel?.getAttribute("aria-labelledby")).toBe(heading?.id);
    expect([...page().querySelectorAll(".offer p")].map(words)).toEqual([
      "$25 for your first two months",
      "Then $25 a month. Cancel any time.",
    ]);
    expect([...page().querySelectorAll("li")].map(words)).toEqual([
      "Your own cloud computer, storage included",
      "5,000 credits to use each week",
    ]);
    expect(control("Start the plan")?.classList).toContain("wide");
    // Nothing takes a message that nothing could answer.
    expect(page().querySelector("textarea")).toBeNull();
    expect(page().querySelector(".suggestions")).toBeNull();

    // The cloud home offers no wake, which would be refused without the plan.
    expect(words(cloud())).toMatch(
      /^Cloud No plan ✓ Verified .+ See your credit Desktop$/,
    );
  });

  it("restarts a lapsed plan for what it owes", {
    timeout: 30_000,
  }, async () => {
    const { page, control, cloud, flushSync } = await start("plan_lapsed");
    expect(words(page().querySelector("h2"))).toBe("Your plan has lapsed");
    expect([...page().querySelectorAll("section.plan p")].map(words)).toEqual([
      expect.stringMatching(/^Your plan ended on \w+ \d+$/),
      "You turned off renewal.",
      expect.stringMatching(
        /^Cloud's computer and files will be deleted on or after \w+ \d+, which /,
      ),
      "12,345 credits",
      "Extra credits are kept, and work again with a plan.",
    ]);
    expect(page().querySelector("li")).toBeNull();
    control("Restart the plan")?.click();
    flushSync();
    expect(words(page().querySelector(".chooser .hint"))).toMatch(
      /^\$50 pays for 2 months, from \w+ \d+ to \w+ \d+(, \d{4})?\.$/,
    );
    expect(page().querySelector("textarea")).toBeNull();
    expect(words(cloud())).toMatch(
      /^Cloud Plan lapsed ✓ Verified .+ See your credit Desktop$/,
    );
  });

  it("pays from a connected wallet", { timeout: 30_000 }, async () => {
    const { views, page, control, flushSync } =
      await start("wallet_charge_slow");
    expect(words(page().querySelector("h2"))).toBe("Start your plan");
    control("Start the plan")?.click();
    flushSync();
    // The wallet connected is picked first.
    const name = views.credits?.methods.wallets[0]?.name;
    control(`Pay $25 with ${name}`)?.click();
    await until(() =>
      expect(words(page().querySelector(".chooser .panel"))).toMatch(
        /^Charging your wallet…/,
      ),
    );
    // The pick holds while it runs.
    const radios = [
      ...page().querySelectorAll<HTMLInputElement>(".chooser input"),
    ];
    expect(radios.filter((radio) => !radio.disabled)).toHaveLength(1);
  });

  it("waits for Stripe's page in the buttons' place, until cancelled", {
    timeout: 30_000,
  }, async () => {
    const { page, control, flushSync } = await start("plan_none");
    control("Start the plan")?.click();
    flushSync();
    const panel = () => words(page().querySelector(".chooser .panel"));
    control("Continue to Stripe")?.click();
    await until(() => expect(panel()).toBe("Opening Stripe…"));
    await until(() =>
      expect(panel()).toBe(
        "Continue on Stripe Waiting for Stripe… Check for updates Cancel",
      ),
    );
    control("Cancel")?.click();
    await until(() => expect(control("Continue to Stripe")).toBeDefined());
    expect(page().querySelector(".chooser .panel")).toBeNull();
  });

  it("turns into the welcome once the plan is paid", {
    timeout: 30_000,
  }, async () => {
    const { page, control, said, opened, cloud, flushSync } =
      await start("checkout_paid");
    control("Start the plan")?.click();
    flushSync();
    control("Continue to Stripe")?.click();
    await until(() => expect(control("Continue on Stripe")).toBeDefined());
    expect(opened).toEqual(["https://checkout.invalid/pay/1"]);
    // Back from Stripe's page, focus is where it was left.
    control("Continue on Stripe")?.focus();

    // The fake pays a few seconds on, with no reload or tap.
    const heading = () => page().querySelector("h2");
    await until(() => expect(words(heading())).toBe("What should we do?"));
    expect(document.activeElement).toBe(heading());
    expect(said()).toEqual([
      expect.stringMatching(/^Paid\. The plan is paid until \w+ \d+/),
    ]);
    expect(page().querySelector("textarea")).not.toBeNull();
    expect(words(cloud())).not.toContain("No plan");
  });

  it("says why a used-up allowance stops it, and takes a message", {
    timeout: 30_000,
  }, async () => {
    const { page, control, cloud } = await start("plan_used_up");
    expect(words(page().querySelector("h2"))).toBe("What should we do?");
    expect(words(page().querySelector(".welcome p"))).toBe(
      "This week's credits are used up. Buy extra credits to " +
        "go on now, or wait for the weekly credits to reset. See your credit",
    );
    expect(control("See your credit")?.getAttribute("href")).toBe("/credits");
    expect(page().querySelector("textarea")).not.toBeNull();
    // The cloud home offers no wake, which the allowance would refuse.
    expect(words(cloud())).toMatch(
      /^Cloud Out of credits ✓ Verified .+ See your credit Desktop$/,
    );
  });

  it("says that what is said and kept is private", {
    timeout: 30_000,
  }, async () => {
    const { page } = await start("signed_in");
    expect(words(page().querySelector(".welcome p"))).toBe(
      "Ask about anything. Only you can read your chats and files.",
    );
    expect(page().querySelector("textarea")).not.toBeNull();
  });

  it("suggests what to ask, and sends one as it reads", {
    timeout: 30_000,
  }, async () => {
    const { page, views } = await start("signed_in");
    const chips = [
      ...page().querySelectorAll<HTMLElement>(".suggestions button"),
    ];
    const said = [
      "Help me understand my blood test results",
      "What should I check before I sign a job offer?",
      "Help me log my mood every night",
    ];
    expect(chips.map(words)).toEqual(said);
    chips[2].click();
    await until(() => expect(views.chat?.title).toBe(said[2]));
  });

  it("says why a chat's message waits, in the core's words", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, page } = await start("plan_used_up");
    const { waitsForCredit } = await import("../main/homes");
    dispatch({ kind: "send", chat: null, text: "A quick fact", model: null });
    await until(() => expect(views.chat?.pending).toBe(true));
    // Its composer stays, for the chat goes on once there's credit.
    expect(page().querySelector("textarea")).not.toBeNull();
    const cloud = views.homes.find((h) => h.id === views.chat?.home);
    expect(cloud?.state.kind).toBe("asleep");
    const usedUp = {
      label: "Out of credits",
      detail:
        "This week's credits are used up. Buy extra credits " +
        "to go on now, or wait for the weekly credits to reset.",
    };
    expect(waitsForCredit(cloud!, views.credits)).toEqual(usedUp);

    // A wake asked for by name is refused, as the core says.
    dispatch({ kind: "wake", home: cloud!.id });
    const refused = () => views.homes.find((h) => h.id === cloud?.id)!;
    await until(() => expect(refused().state.kind).toBe("failed"));
    expect(waitsForCredit(refused(), views.credits)).toEqual(usedUp);
  });

  it("keeps a chat's composer without a plan", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, page } = await start("plan_none");
    await until(() => expect(views.chats.length).toBeGreaterThan(0));
    dispatch({ kind: "open_chat", chat: views.chats[0].id });
    await until(() => expect(page().querySelector("textarea")).not.toBeNull());
    expect(page().querySelector(".plan-welcome")).toBeNull();
  });
});

describe("a model picked on a new chat's page, on the fake", () => {
  /** The fake signed in on a new chat's page, once its settings are read. */
  async function started() {
    const shown = await start("signed_in");
    await until(() => expect(shown.views.settings).not.toBeNull());
    return shown;
  }

  it("is then the settings' model for new chats, and the next new chat's", {
    timeout: 30_000,
  }, async () => {
    const { views, show, picker, choose } = await started();
    expect(views.settings?.model).not.toBe("glm-5.3");
    await choose("GLM 5.3");
    expect(picker("Model")).toBe("Model: GLM 5.3");
    await until(() => expect(views.settings?.model).toBe("glm-5.3"));

    // Settings goes on following the last pick.
    show({ page: "settings" });
    expect(picker("Model for new chats")).toBe(
      "Model for new chats: Last used",
    );
    show({ page: "chat", chat: null });
    expect(picker("Model")).toBe("Model: GLM 5.3");
  });

  it("writes nothing that the settings name already", {
    timeout: 30_000,
  }, async () => {
    const { views, sent, choose } = await started();
    await choose("GLM 5.3");
    await until(() => expect(views.settings?.model).toBe("glm-5.3"));
    await choose("GLM 5.3");
    expect(sent("set_settings")).toHaveLength(1);
  });

  it("is the new chat's alone while the settings fix their model", {
    timeout: 30_000,
  }, async () => {
    const { views, sent, picker, choose, page } = await started();
    const { setSettings } = await import("../lib/views.svelte");
    setSettings(views.settings!, { model_fixed: true });
    await until(() => expect(views.settings?.model_fixed).toBe(true));
    const before = views.settings?.model;
    await choose("GLM 5.3");
    expect(picker("Model")).toBe("Model: GLM 5.3");
    // Only the change that fixed it.
    expect(sent("set_settings")).toHaveLength(1);

    // Its first message names it.
    const box =
      page().querySelector<HTMLTextAreaElement>(".composer textarea")!;
    box.value = "Hi";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    expect(sent("send")).toMatchObject([{ text: "Hi", model: "glm-5.3" }]);
    await until(() => expect(views.chat?.model).toBe("glm-5.3"));
    expect(sent("set_settings")).toHaveLength(1);
    expect(views.settings?.model).toBe(before);
  });

  it("leaves the settings alone, picked in an open chat", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, sent, picker, choose } = await started();
    const before = views.settings?.model;
    dispatch({ kind: "send", chat: null, text: "Hi", model: null });
    await until(() => expect(views.chat?.held).toBe(true));
    await choose("GLM 5.3");
    await until(() => expect(views.chat?.model).toBe("glm-5.3"));
    expect(picker("Model")).toBe("Model: GLM 5.3");
    expect(sent("set_settings")).toEqual([]);
    expect(views.settings?.model).toBe(before);
  });
});

describe("connecting a wallet in the plan's chooser, on the fake", () => {
  // The plan to start, and a lapsed plan's way back, for its price.
  const ways = [
    ["plan_none", "Start the plan", "$25"],
    ["plan_lapsed", "Restart the plan", "$50"],
  ] as const;

  for (const [scenario, opens, price] of ways) {
    it(`pays from a wallet connected there, in ${scenario}`, {
      timeout: 30_000,
    }, async () => {
      const { page, control, pick, said, flushSync } = await start(scenario);
      control(opens)?.click();
      flushSync();
      pick("Connect a wallet");
      // The wallets, under their row, with nothing to pay yet.
      expect(control("Lexe")).toBeDefined();
      expect(words(page().querySelector(".chooser .buttons"))).toBe("Cancel");
      control("Lexe")?.click();

      // Lexe's app approves it a few seconds on: the wallet is then picked.
      const pay = `Pay ${price} with Lexe`;
      await until(() => expect(control(pay)).toBeDefined());
      const picked = page().querySelector<HTMLInputElement>(
        ".chooser input:checked",
      );
      expect(words(picked?.closest("label")?.querySelector(".name"))).toBe(
        "Lexe",
      );

      control(pay)?.click();
      const heading = () => page().querySelector("h2");
      await until(() => expect(words(heading())).toBe("What should we do?"));
      expect(said()).toEqual([
        expect.stringMatching(/^Paid\. The plan is paid until /),
      ]);
    });
  }

  it("ends a wallet's flow, and its tab, as it's cancelled", {
    timeout: 30_000,
  }, async () => {
    const { views, control, pick, opened, tab, flushSync } =
      await start("plan_none");
    control("Start the plan")?.click();
    flushSync();
    pick("Connect a wallet");
    control("Coinos")?.click();
    // Its page, in the click's tab.
    await until(() =>
      expect(opened).toEqual([
        expect.stringMatching(/^https:\/\/wallet\.invalid\//),
      ]),
    );
    expect(tab.close).not.toHaveBeenCalled();

    control("Cancel")?.click();
    flushSync();
    expect(tab.close).toHaveBeenCalled();
    await until(() => expect(views.credits?.connect).toBeNull());
    // The chooser stays, its wallets to pick again.
    await until(() => expect(control("Coinos")).toBeDefined());
  });
});
