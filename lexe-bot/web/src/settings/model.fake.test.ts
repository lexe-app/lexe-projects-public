// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Intent } from "../../wasm/lexe_bot_wasm.js";
import type { Route } from "../lib/router.svelte";
import { startFake } from "../test/fake";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

const SETTING = "Model for new chats";

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * The fake, signed in, on Settings once its settings and models are read:
 * a way to another page, the model pickers, and the settings intents sent
 * from then on.
 */
async function start() {
  vi.resetModules();
  const { views } = await startFake("signed_in");
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("../main/Main.svelte")).default;
  await until(() => {
    expect(views.settings).not.toBeNull();
    expect(views.models).not.toEqual([]);
  });
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");
  const account = session.account;

  const target = document.body.appendChild(document.createElement("div"));
  const mountOn = (route: Route) =>
    mount(Main, { target, props: { route, account } });
  const { navigate } = await import("../lib/router.svelte");
  const detail = "/settings?detail=model";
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
  /** The settings intents sent. */
  const sent = () =>
    intents.mock.calls
      .map(([intent]) => intent as Intent)
      .filter((intent) => intent.kind === "set_settings");
  /** The trigger of the picker labelled `label`. */
  const trigger = (label: string) =>
    target.querySelector<HTMLElement>(`[aria-label^="${label}: "]`);
  /** The label of the picker labelled `label`, naming its choice. */
  const picker = (label: string) => trigger(label)?.getAttribute("aria-label");
  /** The open menu's choices: each one's name, and whether it is checked. */
  const rows = () =>
    [...document.querySelectorAll<HTMLElement>("[role=menuitemradio]")].map(
      (row) => ({
        name: words(row.querySelector(".name")),
        checked: row.getAttribute("aria-checked") === "true",
        cost: words(row.querySelector(".cost")),
      }),
    );
  /** Chooses `name` in the picker labelled `label`. */
  const choose = async (label: string, name: string) => {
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
  return { views, show, sent, trigger, picker, rows, choose, flushSync };
}

describe("Settings' model for new chats, on the fake", () => {
  it("is Last used at first, the first choice, above the models", {
    timeout: 30_000,
  }, async () => {
    const { trigger, picker, rows, flushSync } = await start();
    expect(picker(SETTING)).toBe(`${SETTING}: Last used`);
    expect(words(trigger(SETTING))).toBe("Last used");

    trigger(SETTING)!.click();
    flushSync();
    await until(() => expect(rows()).not.toEqual([]));
    expect(rows()).toEqual([
      { name: "Last used", checked: true, cost: undefined },
      {
        name: "DeepSeek V4.1 Flash 1214",
        checked: false,
        cost: expect.any(String),
      },
      { name: "GLM 5.3", checked: false, cost: expect.any(String) },
      { name: "Kimi K3.1 Pro", checked: false, cost: expect.any(String) },
    ]);
  });

  it("is fixed by a model picked there, which a new chat's pick leaves", {
    timeout: 30_000,
  }, async () => {
    const { views, show, sent, picker, choose } = await start();
    await choose(SETTING, "GLM 5.3");
    expect(sent()).toMatchObject([{ model: "glm-5.3", model_fixed: true }]);
    await until(() => expect(views.settings?.model_fixed).toBe(true));
    expect(picker(SETTING)).toBe(`${SETTING}: GLM 5.3`);

    show({ page: "chat", chat: null });
    expect(picker("Model")).toBe("Model: GLM 5.3");
    await choose("Model", "Kimi K3.1 Pro");
    expect(picker("Model")).toBe("Model: Kimi K3.1 Pro");
    expect(sent()).toHaveLength(1);
    expect(views.settings?.model).toBe("glm-5.3");
  });

  it("follows a new chat's pick again once Last used is picked", {
    timeout: 30_000,
  }, async () => {
    const { views, show, sent, picker, choose } = await start();
    await choose(SETTING, "GLM 5.3");
    await until(() => expect(views.settings?.model_fixed).toBe(true));
    await choose(SETTING, "Last used");
    expect(sent().at(-1)).toMatchObject({
      model: "glm-5.3",
      model_fixed: false,
    });
    await until(() => expect(views.settings?.model_fixed).toBe(false));
    expect(picker(SETTING)).toBe(`${SETTING}: Last used`);

    show({ page: "chat", chat: null });
    await choose("Model", "Kimi K3.1 Pro");
    expect(sent().at(-1)).toMatchObject({
      model: "kimi-k3.1-pro",
      model_fixed: false,
    });
    await until(() => expect(views.settings?.model).toBe("kimi-k3.1-pro"));

    show({ page: "settings", section: "agent" });
    expect(picker(SETTING)).toBe(`${SETTING}: Last used`);
    show({ page: "chat", chat: null });
    expect(picker("Model")).toBe("Model: Kimi K3.1 Pro");
  });
});
