// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario, HomeView } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

const until = (check: () => void, timeout = 30_000) =>
  vi.waitFor(check, { timeout, interval: 10 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

const WAKING = "Waking Cloud…";
/** What a view that no wake can help says: its own words, then the row's. */
const cannotWake = (...row: string[]) =>
  ["The desktop can't wake now.", ...row].join(" ");

let unmountApp = () => {};
let watching: MutationObserver | null = null;
afterEach(() => {
  watching?.disconnect();
  unmountApp();
  document.body.replaceChildren();
});

/**
 * The app on the fake's `scenario`, no chat open, once its cloud home's
 * state is `kind`, with the view of its desktop opened from the sidebar.
 */
async function openDesktop(scenario: FakeScenario, kind: string) {
  vi.resetModules();
  const { views } = await startFake(scenario);
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("../main/Main.svelte")).default;
  const cloud = () => views.homes.find((h: HomeView) => h.kind === "cloud");
  await until(() => expect(cloud()?.state.kind).toBe(kind));
  await until(() => expect(views.credits).not.toBeNull());
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");

  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(Main, {
    target,
    props: { route: { page: "chat", chat: null }, account: session.account },
  });
  unmountApp = () => unmount(app);
  flushSync();

  // Whether the view ever says that it waits for the wake.
  let waited = false;
  watching = new MutationObserver(() => {
    waited ||= !!words(document.body)?.includes(WAKING);
  });
  watching.observe(document.body, {
    childList: true,
    subtree: true,
    characterData: true,
  });
  target.querySelector<HTMLButtonElement>(".homes button.desktop")!.click();
  flushSync();

  const view = () =>
    document.querySelector<HTMLDialogElement>("dialog.desktop");
  /** The view's words once it closed, and its controls but Close. */
  const closed = async () => {
    const note = () => view()?.querySelector(".over [role=note]");
    await until(() => expect(note()).toBeTruthy());
    const over = view()!.querySelector(".over")!;
    const controls = [...over.querySelectorAll("button, a")].map(words);
    return { words: words(over), controls };
  };
  return { view, closed, waited: () => waited };
}

describe("the desktop of a home no wake can help, on the fake", () => {
  it("says the account is out of credit at once, with the credit page", {
    timeout: 60_000,
  }, async () => {
    const { view, closed, waited } = await openDesktop("no_credit", "asleep");
    expect(await closed()).toEqual({
      words: cannotWake("Credit below zero", "See your credit"),
      controls: ["See your credit"],
    });
    expect(waited()).toBe(false);

    view()!.querySelector<HTMLAnchorElement>(".over a")!.click();
    await until(() => expect(view()).toBeNull());
    expect(location.pathname).toBe("/credits");
  });

  it("says the home has no computer until a plan, with the credit page", {
    timeout: 60_000,
  }, async () => {
    const { closed, waited } = await openDesktop(
      "computer_deleted",
      "no_computer",
    );
    expect(await closed()).toEqual({
      words: cannotWake(
        "No computer",
        "Gets a new computer with the plan",
        "See your credit",
      ),
      controls: ["See your credit"],
    });
    expect(waited()).toBe(false);
  });

  it("says the home has no computer, offering no wake that makes one", {
    timeout: 60_000,
  }, async () => {
    const { closed, waited } = await openDesktop(
      "computer_deleted_active",
      "no_computer",
    );
    expect(await closed()).toEqual({
      words: cannotWake("No computer", "Gets a new computer when you write"),
      controls: [],
    });
    expect(waited()).toBe(false);
  });
});

describe("the desktop of Cloud without its computer, on the fake", () => {
  it("says the plan brings the computer, waking nothing, with the plan", {
    timeout: 60_000,
  }, async () => {
    const { view, closed, waited } = await openDesktop(
      "free_day_left",
      "asleep",
    );
    expect(await closed()).toEqual({
      words:
        "On free credits, Cloud runs without its computer, so it has no " +
        "desktop. A computer comes with the plan. See the plan",
      controls: ["See the plan"],
    });
    expect(waited()).toBe(false);

    view()!.querySelector<HTMLAnchorElement>(".over a")!.click();
    await until(() => expect(view()).toBeNull());
    expect(location.pathname).toBe("/credits");
  });
});

describe("the desktop of a halted home, on the fake", () => {
  // A halt stops the agent, not the computer, so the view goes on to ask the
  // host for the desktop, which the fake has none of.
  it("opens it as any other's, as far as the fake can show", {
    timeout: 60_000,
  }, async () => {
    const { closed } = await openDesktop("home_halted", "halted");
    expect(await closed()).toEqual({
      words: "The fake has no desktop.",
      controls: [],
    });
  });
});

describe("the desktop of a home whose wake failed for now, on the fake", () => {
  for (const [scenario, why] of [
    ["cloud_start_failed", "Cloud's new server failed to start."],
    ["cloud_no_host", "No server has room for Cloud now."],
  ] as const) {
    it(`wakes it, and says why it failed, to try again: ${scenario}`, {
      timeout: 60_000,
    }, async () => {
      const { closed, waited } = await openDesktop(scenario, "failed");
      const { words: said, controls } = await closed();
      expect(said).toMatch(new RegExp(`^${why} Try again`));
      expect(controls).toEqual([]);
      expect(waited()).toBe(true);
    });
  }
});
