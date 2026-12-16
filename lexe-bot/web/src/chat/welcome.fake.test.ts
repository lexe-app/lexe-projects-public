// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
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
 * records them.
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
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("../main/Main.svelte")).default;
  const { live } = await import("../lib/announce.svelte");
  await until(() => expect(views.credits).not.toBeNull());
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");

  const target = document.body.appendChild(document.createElement("div"));
  const route = { page: "chat", chat: null } as const;
  const shown = mount(Main, {
    target,
    props: { route, account: session.account },
  });
  unmountApp = () => unmount(shown);
  flushSync();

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
  return {
    views,
    dispatch,
    live,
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
    // The credit page's card, named by the heading, its offer the core's,
    // with a month free.
    const card = page().querySelector("section.plan");
    expect(card?.getAttribute("aria-labelledby")).toBe(heading?.id);
    expect([...page().querySelectorAll("p")].map(words)).toEqual([
      "$25 for your first two months",
      "Then $25 a month. Cancel any time.",
    ]);
    expect([...page().querySelectorAll("li")].map(words)).toEqual([
      "Your own cloud computer, storage included",
      "5,000 credits to use each week",
    ]);
    expect(control("Start the plan")?.classList).not.toContain("secondary");
    // Nothing takes a message that nothing could answer.
    expect(page().querySelector("textarea")).toBeNull();
    expect(page().querySelector(".suggestions")).toBeNull();
    // A wallet connects here, in the plan's place, to pay with.
    expect(control("Pay with Bitcoin instead")?.tagName).toBe("BUTTON");

    // The cloud home offers no wake, which would be refused without the plan.
    expect(words(cloud())).toMatch(
      /^Cloud No plan ✓ Verified .+ See your credit Desktop$/,
    );
  });

  it("asks what a lapsed plan owes", { timeout: 30_000 }, async () => {
    const { page, control, cloud } = await start("plan_lapsed");
    expect(words(page().querySelector("h2"))).toBe("Your plan has lapsed");
    // What it owes, with no plan to start.
    expect([...page().querySelectorAll("p")].map(words)).toEqual([
      expect.stringMatching(/^The plan ended on .+\. Pay \$50 to come back/),
      expect.stringMatching(/^Pay by .+ to keep your computer and its files/),
    ]);
    expect(page().querySelector("li")).toBeNull();
    expect(control("Pay $50")).toBeDefined();
    expect(page().querySelector("textarea")).toBeNull();
    expect(words(cloud())).toMatch(
      /^Cloud Plan lapsed ✓ Verified .+ See your credit Desktop$/,
    );
  });

  it("pays from a connected wallet", { timeout: 30_000 }, async () => {
    const { page, control } = await start("wallet_charge_slow");
    expect(words(page().querySelector("h2"))).toBe("Start your plan");
    control("Start the plan from wallet")?.click();
    await until(() =>
      expect(words(page().querySelector(".panel"))).toMatch(
        /^Charging your wallet…/,
      ),
    );
    // With a wallet connected, no other is offered.
    expect(control("Pay with Bitcoin instead")).toBeUndefined();
  });

  it("says why a used-up allowance stops it, and takes a message", {
    timeout: 30_000,
  }, async () => {
    const { page, control, cloud } = await start("plan_used_up");
    expect(words(page().querySelector("h2"))).toBe("What should we do?");
    expect(words(page().querySelector(".welcome p"))).toBe(
      "lexe.bot has a computer of its own, and only you can see what's on " +
        "it. It can search the web, keep files, and work on a schedule. " +
        "This week's allowance is used up. Add credits to go on now, or " +
        "wait for it to reset. See your credit",
    );
    expect(control("See your credit")?.getAttribute("href")).toBe("/credits");
    expect(page().querySelector("textarea")).not.toBeNull();
    // The cloud home offers no wake, which the allowance would refuse.
    expect(words(cloud())).toMatch(
      /^Cloud Allowance used up ✓ Verified .+ See your credit Desktop$/,
    );
  });

  it("says a home that can run wakes as you write", {
    timeout: 30_000,
  }, async () => {
    const { page } = await start("signed_in");
    expect(words(page().querySelector(".welcome p"))).toBe(
      "lexe.bot has a computer of its own, and only you can see what's on " +
        "it. It can search the web, keep files, and work on a schedule. " +
        "It's asleep now, and wakes as you start to write.",
    );
    expect(page().querySelector("textarea")).not.toBeNull();
  });

  it("suggests what it can do, and sends one as it reads", {
    timeout: 30_000,
  }, async () => {
    const { page, views } = await start("signed_in");
    const chips = [
      ...page().querySelectorAll<HTMLElement>(".suggestions button"),
    ];
    const said = [
      "Find this week's top science news",
      "Plan a weekend in Lisbon and save it as a file",
      "Remind me every Monday at 9 to water the plants",
    ];
    expect(chips.map(words)).toEqual(said);
    chips[2].click();
    await until(() => expect(views.chat?.title).toBe(said[2]));
  });

  it("turns into the welcome once the plan is paid", {
    timeout: 30_000,
  }, async () => {
    const { page, control, live, opened, cloud } = await start("checkout_paid");
    control("Start the plan")?.click();
    await until(() => expect(control("Continue on Stripe")).toBeDefined());
    expect(opened).toEqual(["https://checkout.invalid/pay/1"]);
    // Back from Stripe's page, focus is where it was left.
    control("Continue on Stripe")?.focus();

    // The fake pays a few seconds on, with no reload or tap.
    const heading = () => page().querySelector("h2");
    await until(() => expect(words(heading())).toBe("What should we do?"));
    expect(document.activeElement).toBe(heading());
    await until(() =>
      expect(live.message).toMatch(/^Paid\. The plan is paid until \w+ \d+/),
    );
    expect(page().querySelector("textarea")).not.toBeNull();
    expect(words(cloud())).not.toContain("No plan");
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
      label: "Allowance used up",
      detail:
        "This week's allowance is used up. Add credits to go on now, or " +
        "wait for it to reset.",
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

describe("paying with Bitcoin on a new chat's page, on the fake", () => {
  // The plan to start, and a lapsed plan's way back: by card, or from the
  // wallet, whose button is filled beside the offer alone.
  const ways = [
    ["plan_none", "Start the plan", "Start the plan from wallet", true],
    ["plan_lapsed", "Pay $50", "Pay $50 from wallet", false],
  ] as const;

  for (const [scenario, byCard, fromWallet, filled] of ways) {
    describe(scenario, () => {
      it("shows the wallets in the plan's place, and the plan again", {
        timeout: 30_000,
      }, async () => {
        const { page, control, flushSync } = await start(scenario);
        const heading = page().querySelector("h2");
        const way = control("Pay with Bitcoin instead")!;
        way.focus();
        way.click();
        flushSync();
        // The wallets, named by the page's heading, with none of their own.
        expect(page().querySelector("section.plan")).toBeNull();
        const wallets = page().querySelector("section.wallet");
        expect(wallets?.getAttribute("aria-labelledby")).toBe(heading?.id);
        expect(wallets?.querySelector("h2")).toBeNull();
        expect(control("Lexe")).toBeDefined();
        // The one button, which keeps the focus.
        expect(words(way)).toBe("Pay by card instead");
        expect(document.activeElement).toBe(way);

        way.click();
        flushSync();
        expect(page().querySelector("section.wallet")).toBeNull();
        expect(control(byCard)).toBeDefined();
        expect(words(way)).toBe("Pay with Bitcoin instead");
        expect(document.activeElement).toBe(way);
      });

      it("hides the way to Bitcoin while Stripe's page comes or is open", {
        timeout: 30_000,
      }, async () => {
        const { page, control } = await start(scenario);
        const panel = () => words(page().querySelector(".panel"));
        control(byCard)?.click();
        await until(() => expect(panel()).toBe("Opening Stripe…"));
        expect(control("Pay with Bitcoin instead")).toBeUndefined();
        await until(() =>
          expect(panel()).toBe(
            "Continue on Stripe Waiting for Stripe… Check for updates Cancel",
          ),
        );
        expect(control("Pay with Bitcoin instead")).toBeUndefined();

        control("Cancel")?.click();
        await until(() =>
          expect(control("Pay with Bitcoin instead")).toBeDefined(),
        );
        expect(control(byCard)).toBeDefined();
      });

      it("pays from a wallet connected in the plan's place", {
        timeout: 30_000,
      }, async () => {
        const { page, control, live, flushSync } = await start(scenario);
        control("Pay with Bitcoin instead")?.click();
        flushSync();
        control("Lexe")?.click();
        // Lexe's app approves it a few seconds on: the plan shows again, to
        // pay from that wallet alone.
        await until(() => expect(control(fromWallet)).toBeDefined());
        expect(page().querySelector("section.wallet")).toBeNull();
        expect(control(byCard)).toBeUndefined();
        expect(!control(fromWallet)?.classList.contains("secondary")).toBe(
          filled,
        );
        expect(control("Pay by card instead")).toBeDefined();

        control(fromWallet)?.click();
        const heading = () => page().querySelector("h2");
        await until(() => expect(words(heading())).toBe("What should we do?"));
        await until(() =>
          expect(live.message).toMatch(/^Paid\. The plan is paid until /),
        );
      });
    });
  }

  it("ends a wallet's flow left for the card", {
    timeout: 30_000,
  }, async () => {
    const { views, page, control, opened, tab, flushSync } =
      await start("plan_none");
    control("Pay with Bitcoin instead")?.click();
    flushSync();
    control("Coinos")?.click();
    // Its page, in the click's tab.
    await until(() =>
      expect(opened).toEqual([
        expect.stringMatching(/^https:\/\/wallet\.invalid\//),
      ]),
    );
    expect(tab.close).not.toHaveBeenCalled();

    control("Pay by card instead")?.click();
    flushSync();
    expect(tab.close).toHaveBeenCalled();
    await until(() => expect(views.credits?.connect).toBeNull());
    expect(page().querySelector("section.wallet")).toBeNull();
    expect(control("Start the plan")).toBeDefined();
  });
});
