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
 * is read, with Stripe's pages opened in a blank tab that records them.
 */
async function start(scenario: FakeScenario) {
  vi.resetModules();
  const opened: string[] = [];
  const tab = { opener: null, closed: false, location: {} };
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
  return { views, dispatch, live, page, control, cloud, opened, flushSync };
}

describe("a new chat's page, on the fake", () => {
  it("is the plan, without a plan", { timeout: 30_000 }, async () => {
    const { page, control, cloud } = await start("plan_none");
    const heading = page().querySelector("h2");
    expect(words(heading)).toBe("Start your plan");
    // The credit page's card, named by the heading, its price the offer's.
    const card = page().querySelector("section.plan");
    expect(card?.getAttribute("aria-labelledby")).toBe(heading?.id);
    expect([...page().querySelectorAll("p")].map(words)).toEqual([
      "lexe.bot runs on a plan.",
      "$25 a month: your cloud computer, its storage, and a weekly " +
        "allowance of use.",
    ]);
    expect(control("Start the plan")).toBeDefined();
    // Nothing takes a message that nothing could answer.
    expect(page().querySelector("textarea")).toBeNull();
    expect(page().querySelector(".suggestions")).toBeNull();
    // The credit page connects a wallet to pay with.
    expect(control("Pay with Bitcoin")?.getAttribute("href")).toBe("/credits");

    // The cloud home offers no wake, which would be refused without the plan.
    expect(words(cloud())).toMatch(
      /^Cloud No plan ✓ Verified .+ See your credit Desktop$/,
    );
  });

  it("asks what a lapsed plan owes", { timeout: 30_000 }, async () => {
    const { page, control, cloud } = await start("plan_lapsed");
    expect(words(page().querySelector("h2"))).toBe("Your plan has lapsed");
    const lines = [...page().querySelectorAll("p")].map(words);
    expect(lines[0]).toMatch(/^The plan ended on .+\. Pay \$50 to come back/);
    expect(lines).not.toContain("lexe.bot runs on a plan.");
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
    expect(control("Pay with Bitcoin")).toBeUndefined();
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
    await until(() => expect(control("Pay on Stripe")).toBeDefined());
    expect(opened).toEqual(["https://checkout.invalid/pay/1"]);
    // Back from Stripe's page, focus is where it was left.
    control("Pay on Stripe")?.focus();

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
