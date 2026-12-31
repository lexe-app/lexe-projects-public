// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario, Intent } from "../../wasm/lexe_bot_wasm.js";
import type { Route } from "../lib/router.svelte";
import { startFake } from "../test/fake";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

const SETTING = "Effort for new chats";
const MODEL = "Model for new chats";
const COMPOSER = "Reasoning effort";

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * The fake in `scenario`, signed in, on Settings once its settings and
 * models are read: a way to another page, the pickers, and the intents sent
 * from then on.
 */
async function start(scenario: FakeScenario = "signed_in") {
  vi.resetModules();
  const { views } = await startFake(scenario);
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("../main/Main.svelte")).default;
  await until(() => {
    expect(views.settings).not.toBeNull();
    expect(views.settings?.loading ?? false).toBe(false);
    expect(views.models).not.toEqual([]);
  });
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");
  const account = session.account;

  const target = document.body.appendChild(document.createElement("div"));
  const mountOn = (route: Route) =>
    mount(Main, { target, props: { route, account } });
  const { navigate } = await import("../lib/router.svelte");
  const detail = "/settings?detail=effort";
  navigate(detail, { replace: true });
  let shown = mountOn({ page: "settings", section: "agent" });
  unmountApp = () => unmount(shown);
  flushSync();
  /** Shows the page of `route`, in place of the one shown. */
  const show = (route: Route) => {
    unmount(shown);
    navigate(route.page === "settings" ? detail : "/", { replace: true });
    shown = mountOn(route);
    flushSync();
  };
  const intents = vi.spyOn(Client.prototype, "dispatch");
  /** The intents sent, of `kind`. */
  const sent = (kind: Intent["kind"]) =>
    intents.mock.calls
      .map(([intent]) => intent as Intent)
      .filter((intent) => intent.kind === kind);
  /** The trigger of the picker labelled `label`, once it names its choice. */
  const trigger = (label: string) =>
    target.querySelector<HTMLElement>(`[aria-label^="${label}: "]`);
  /** The label of the picker labelled `label`, naming its choice. */
  const picker = (label: string) => trigger(label)?.getAttribute("aria-label");
  /** Whether the picker labelled `label` waits, and so can't be opened. */
  const waits = (label: string) =>
    trigger(label)?.getAttribute("aria-busy") === "true";
  /** The open menu's choices: each one's name, and whether it is checked. */
  const rows = () =>
    [...document.querySelectorAll<HTMLElement>("[role=menuitemradio]")].map(
      (row) => ({
        name: words(row.querySelector(".name")),
        checked: row.getAttribute("aria-checked") === "true",
      }),
    );
  /** Chooses `name` in the picker labelled `label`, once it waits on nothing. */
  const choose = async (label: string, name: string) => {
    await until(() =>
      expect(trigger(label)?.getAttribute("aria-busy")).toBeNull(),
    );
    trigger(label)!.click();
    flushSync();
    const row = () =>
      [...document.querySelectorAll<HTMLElement>("[role=menuitemradio]")].find(
        (r) => words(r.querySelector(".name")) === name,
      );
    await until(() => expect(row()).toBeDefined());
    row()!.click();
    flushSync();
  };
  /** The titles of Settings' cards about the agent, in order. */
  const titles = () =>
    views.settings?.overview?.cards
      .find((card) => card.kind === "agent")
      ?.rows.map((row) => row.label) ?? [];
  return {
    views,
    show,
    sent,
    trigger,
    picker,
    waits,
    rows,
    choose,
    titles,
    flushSync,
  };
}

describe("Settings' effort for new chats, on the fake", () => {
  it("is Last used at first, above Default and the model's levels", {
    timeout: 30_000,
  }, async () => {
    const { views, trigger, picker, rows, titles, flushSync } = await start();
    expect(picker(SETTING)).toBe(`${SETTING}: Last used`);
    expect(words(trigger(SETTING))).toBe("Last used");
    // Right under the model's.
    expect(titles()).toContain(SETTING);
    expect(titles()[titles().indexOf(SETTING) - 1]).toBe(MODEL);

    trigger(SETTING)!.click();
    flushSync();
    await until(() => expect(rows()).not.toEqual([]));
    // The levels of the model that new chats start on, as the composer
    // names them.
    const id = views.settings?.new_chat_model;
    const efforts = views.models.find((m) => m.id === id)?.efforts ?? [];
    expect(efforts).not.toEqual([]);
    const levels = efforts.map((e) => e[0].toUpperCase() + e.slice(1));
    expect(rows()).toEqual([
      { name: "Last used", checked: true },
      { name: "Default", checked: false },
      ...levels.map((name) => ({ name, checked: false })),
    ]);
  });

  it("is fixed by a level picked there, which a new chat's pick leaves", {
    timeout: 30_000,
  }, async () => {
    const { views, show, sent, picker, waits, choose } = await start();
    await choose(SETTING, "High");
    expect(sent("fix_new_chat_effort")).toEqual([
      { kind: "fix_new_chat_effort", effort: "high" },
    ]);
    await until(() => expect(views.settings?.effort_fixed).toBe(true));
    expect(picker(SETTING)).toBe(`${SETTING}: High`);

    show({ page: "chat", chat: null });
    expect(picker(COMPOSER)).toBe(`${COMPOSER}: High`);
    await choose(COMPOSER, "Low");
    expect(picker(COMPOSER)).toBe(`${COMPOSER}: Low`);
    // The core is told, and keeps the settings as they are.
    expect(sent("set_new_chat_effort")).toHaveLength(1);
    await until(() => expect(waits(COMPOSER)).toBe(false));
    expect(views.settings?.effort).toBe("high");
    expect(views.settings?.effort_fixed).toBe(true);
  });

  it("is fixed on no effort by Default", { timeout: 30_000 }, async () => {
    const { views, show, sent, picker, choose } = await start();
    show({ page: "chat", chat: null });
    await choose(COMPOSER, "High");
    await until(() => expect(views.settings?.effort).toBe("high"));

    show({ page: "settings", section: "agent" });
    await choose(SETTING, "Default");
    expect(sent("fix_new_chat_effort")).toEqual([
      { kind: "fix_new_chat_effort", effort: null },
    ]);
    await until(() => expect(views.settings?.effort_fixed).toBe(true));
    expect(views.settings?.effort ?? null).toBeNull();
    expect(picker(SETTING)).toBe(`${SETTING}: Default`);
  });

  it("follows a new chat's pick again once Last used is picked", {
    timeout: 30_000,
  }, async () => {
    const { views, show, sent, picker, choose } = await start("effort_fixed");
    expect(picker(SETTING)).toBe(`${SETTING}: High`);
    await choose(SETTING, "Last used");
    expect(sent("unfix_new_chat_effort")).toHaveLength(1);
    await until(() =>
      expect(views.settings?.effort_fixed ?? false).toBe(false),
    );
    expect(picker(SETTING)).toBe(`${SETTING}: Last used`);
    // The effort it was fixed on is the last used, until another is.
    expect(views.settings?.effort).toBe("high");

    show({ page: "chat", chat: null });
    expect(picker(COMPOSER)).toBe(`${COMPOSER}: High`);
    await choose(COMPOSER, "Low");
    await until(() => expect(views.settings?.effort).toBe("low"));
    show({ page: "settings", section: "agent" });
    expect(picker(SETTING)).toBe(`${SETTING}: Last used`);
  });

  it("waits, naming the choice, its menu shut, while it is on its way", {
    timeout: 30_000,
  }, async () => {
    const { views, trigger, picker, waits, choose, flushSync } =
      await start("sync_slow");
    await choose(SETTING, "High");
    await until(() => expect(waits(SETTING)).toBe(true));
    expect(picker(SETTING)).toBe(`${SETTING}: High`);
    trigger(SETTING)!.click();
    flushSync();
    expect(document.querySelector("[role=menu]")).toBeNull();

    await until(() => expect(waits(SETTING)).toBe(false));
    expect(views.settings?.effort_fixed).toBe(true);
    expect(picker(SETTING)).toBe(`${SETTING}: High`);
  });

  it("is absent where the model for new chats takes no effort", {
    timeout: 30_000,
  }, async () => {
    const { titles, picker } = await start("model_quiet");
    expect(picker(SETTING)).toBeUndefined();
    expect(titles()).toContain(MODEL);
    expect(titles()).not.toContain(SETTING);
  });
});
