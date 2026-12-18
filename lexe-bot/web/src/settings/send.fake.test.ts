// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  FakeScenario,
  Intent,
  SendMode,
} from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 5 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * Settings on the fake's `scenario`, once its send setting shows as `send`:
 * the row, its dialog, and the settings intents sent from then on.
 */
async function start(scenario: FakeScenario, send: SendMode) {
  vi.resetModules();
  history.replaceState(null, "", "/settings");
  const { views, dispatch } = await startFake(scenario);
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const App = (await import("../App.svelte")).default;
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(App, { target });
  unmountApp = () => unmount(app);

  const row = () => target.querySelector<HTMLLabelElement>("label.send")!;
  const box = () => row().querySelector("input")!;
  await until(() => {
    flushSync();
    expect(views.settings?.send.mode).toBe(send);
    expect(box().checked).toBe(send === "auto");
  });

  const intents = vi.spyOn(Client.prototype, "dispatch");
  const sent = () =>
    intents.mock.calls
      .map(([intent]) => intent as Intent)
      .filter((intent) => intent.kind === "set_settings");
  /** The settings as shown, as an intent would carry them. */
  const shown = () => {
    const { model, model_fixed, mode, send, memory } = views.settings!;
    const kept = { model, model_fixed, mode, send: send.mode, memory };
    return { kind: "set_settings", ...kept } satisfies Intent;
  };
  const dialog = () => document.querySelector("dialog");
  /** Presses the switch; the dialog it opens, if any. */
  const press = () => {
    box().click();
    flushSync();
    return dialog();
  };
  /** A button of the dialog, by its words. */
  const button = (name: string) =>
    [...dialog()!.querySelectorAll("button")].find((b) => words(b) === name)!;
  /** Lets the dialog's answer reach the page. */
  const settle = async () => {
    await new Promise((resolve) => setTimeout(resolve));
    flushSync();
  };
  return {
    views,
    dispatch,
    target,
    flushSync,
    row,
    box,
    sent,
    shown,
    press,
    button,
    settle,
  };
}

describe("sending without asking, in Settings on the fake", () => {
  it("is a switch under the approval mode, in the view's words", {
    timeout: 30_000,
  }, async () => {
    const { views, row, box } = await start("mail_connected", "ask");
    const group = row().closest("fieldset")!;
    expect(words(group.querySelector("legend"))).toBe(
      "Before the agent changes things",
    );
    expect(group.lastElementChild).toBe(row());
    expect(box().type).toBe("checkbox");
    expect(box().disabled).toBe(false);
    const { label, detail } = views.settings!.send;
    expect(words(row())).toBe(`${label} ${detail}`);
    expect(words(row().querySelector(".hint"))).toBe(detail);
    expect(document.querySelector("dialog")).toBeNull();
  });

  it("asks first, and Cancel, a click outside or Back write nothing", {
    timeout: 30_000,
  }, async () => {
    const { views, box, sent, press, button, settle } = await start(
      "mail_connected",
      "ask",
    );
    const { confirm } = views.settings!.send;

    // The dialog: the view's words, the act in the destructive style, and
    // Cancel focused.
    let dialog = press()!;
    expect(dialog.open).toBe(true);
    expect(box().checked).toBe(false);
    expect(words(dialog.querySelector("h2"))).toBe(confirm.title);
    expect(words(dialog.querySelector("p"))).toBe(confirm.body);
    const buttons = [...dialog.querySelectorAll("button")].map(words);
    expect(buttons).toEqual(["Cancel", confirm.action]);
    expect(button(confirm.action).classList).toContain("danger");
    expect(document.activeElement).toBe(button("Cancel"));

    button("Cancel").click();
    await settle();
    expect(document.querySelector("dialog")).toBeNull();

    // A click on the backdrop targets the dialog itself.
    dialog = press()!;
    dialog.click();
    await settle();
    expect(document.querySelector("dialog")).toBeNull();

    press();
    window.dispatchEvent(new PopStateEvent("popstate"));
    await settle();
    expect(document.querySelector("dialog")).toBeNull();

    expect(sent()).toEqual([]);
    expect(views.settings?.send.mode).toBe("ask");
    expect(box().checked).toBe(false);
  });

  it("turns on once confirmed, the rest as shown", {
    timeout: 30_000,
  }, async () => {
    const { views, row, box, sent, shown, press, button, settle } = await start(
      "mail_connected",
      "ask",
    );
    const before = shown();
    const asking = views.settings!.send.detail;
    press();
    button(views.settings!.send.confirm.action).click();
    await settle();
    expect(sent()).toEqual([{ ...before, send: "auto" }]);
    await until(() => expect(box().checked).toBe(true));
    const detail = words(row().querySelector(".hint"));
    expect(detail).toBe(views.settings!.send.detail);
    expect(detail).not.toBe(asking);
  });

  it("keeps what changed while it asked", { timeout: 30_000 }, async () => {
    const { views, dispatch, box, sent, shown, press, button, settle } =
      await start("mail_connected", "ask");
    press();
    // Meanwhile, the memory turns over.
    const memory = !views.settings!.memory;
    dispatch({ ...shown(), memory });
    await until(() => expect(views.settings?.memory).toBe(memory));
    button(views.settings!.send.confirm.action).click();
    await settle();
    expect(sent().at(-1)).toEqual({ ...shown(), send: "auto", memory });
    await until(() => expect(box().checked).toBe(true));
  });

  it("turns off at once, asking nothing", { timeout: 30_000 }, async () => {
    const { views, row, box, sent, shown, press } = await start(
      "send_auto",
      "auto",
    );
    const before = shown();
    expect(words(row().querySelector(".hint"))).toBe(
      views.settings!.send.detail,
    );
    expect(press()).toBeNull();
    expect(sent()).toEqual([{ ...before, send: "ask" }]);
    await until(() => expect(views.settings?.send.mode).toBe("ask"));
    expect(box().checked).toBe(false);
    expect(words(row().querySelector(".hint"))).toBe(
      views.settings!.send.detail,
    );
  });
});

describe("the other agent settings, with sending on", () => {
  it("keep it on as the mode changes, and it shows in either", {
    timeout: 30_000,
  }, async () => {
    const { views, target, flushSync, box, sent, shown } = await start(
      "send_auto",
      "auto",
    );
    const before = shown();
    expect(before.mode).toBe("auto");
    const ask = [...target.querySelectorAll("label.radio")].find(
      (label) => words(label) === "Ask me first",
    )!;
    ask.querySelector("input")!.click();
    flushSync();
    expect(sent()).toEqual([{ ...before, mode: "ask" }]);
    expect(sent()[0]).toMatchObject({ send: "auto" });

    await until(() => expect(views.settings?.mode).toBe("ask"));
    flushSync();
    expect(box().checked).toBe(true);
    expect(box().disabled).toBe(false);
  });

  it("keep it on as the model changes", { timeout: 30_000 }, async () => {
    const { views, target, flushSync, sent, shown } = await start(
      "send_auto",
      "auto",
    );
    const before = shown();
    const trigger = [...target.querySelectorAll("button")].find((b) =>
      b.getAttribute("aria-label")?.startsWith("Model for new chats:"),
    )!;
    trigger.click();
    flushSync();
    const other = await vi.waitFor(() => {
      const rows = document.querySelectorAll<HTMLElement>(
        "[role=menuitemradio][aria-checked=false]",
      );
      expect(rows.length).toBeGreaterThan(0);
      return rows[0];
    });
    other.click();
    flushSync();
    const model = views.models.find(
      (m) => words(other.querySelector(".name")) === m.name,
    )!.id;
    expect(model).not.toBe(before.model);
    expect(sent()).toEqual([{ ...before, model, model_fixed: true }]);
    expect(sent()[0]).toMatchObject({ send: "auto" });
  });

  it("keep it on as the memory changes", { timeout: 30_000 }, async () => {
    const { target, flushSync, sent, shown } = await start("send_auto", "auto");
    const before = shown();
    const memory = [...target.querySelectorAll("label.check")].find((label) =>
      words(label)?.startsWith("Remember across chats"),
    )!;
    memory.querySelector("input")!.click();
    flushSync();
    expect(sent()).toEqual([{ ...before, memory: !before.memory }]);
    expect(sent()[0]).toMatchObject({ send: "auto" });
  });
});
