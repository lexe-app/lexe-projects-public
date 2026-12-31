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

const ASK = "Ask me first";
const GO_AHEAD = "Go ahead without asking";
/** The approval mode's setting. */
const modeGroup = (target: Element) =>
  [...target.querySelectorAll("fieldset")].find(
    (group) =>
      words(group.querySelector("legend")) ===
      "Before the agent changes things",
  )!;
/** `group`'s radio that says `option`. */
const radio = (group: Element, option: string) =>
  [...group.querySelectorAll("label.option")]
    .find((label) => words(label) === option)!
    .querySelector("input")!;

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * Settings on the fake's `scenario`, once its send setting shows as `send`:
 * its radios, their dialog, and the settings intents sent from then on.
 */
async function start(scenario: FakeScenario, send: SendMode) {
  vi.resetModules();
  history.replaceState(null, "", "/settings?detail=sending");
  const { views, dispatch } = await startFake(scenario);
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const App = (await import("../App.svelte")).default;
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(App, { target });
  unmountApp = () => unmount(app);

  const { navigate } = await import("../lib/router.svelte");
  const open = (id: string) => {
    navigate(`/settings?detail=${id}`);
    flushSync();
  };
  const group = () =>
    target.querySelector("fieldset[aria-describedby=send-hint]")!;
  /** The option that is chosen, by its words. */
  const chosen = () => {
    const checked = group().querySelectorAll("input:checked");
    expect(checked).toHaveLength(1);
    return words(checked[0].closest("label"));
  };
  const hint = () => words(group().querySelector(".hint"));
  await until(() => {
    flushSync();
    expect(views.settings?.send.mode).toBe(send);
    expect(chosen()).toBe(send === "ask" ? ASK : GO_AHEAD);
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
  /** Chooses `option`; the dialog it opens, if any. */
  const press = (option: string) => {
    radio(group(), option).click();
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
    group,
    open,
    navigate,
    chosen,
    hint,
    sent,
    shown,
    press,
    button,
    settle,
  };
}

describe("sending without asking, in Settings on the fake", () => {
  it("is asked in the view's words", {
    timeout: 30_000,
  }, async () => {
    const { views, target, group, open } = await start("mail_connected", "ask");
    const { label, detail } = views.settings!.send;
    expect(group().tagName).toBe("FIELDSET");
    expect([...group().children].map(words)).toEqual([
      label,
      `${ASK} ${GO_AHEAD}`,
      detail,
    ]);
    expect(words(group().querySelector("legend"))).toBe(label);
    const options = (group: Element) =>
      [...group.querySelectorAll("label.option")].map(words);
    const sending = options(group());
    open("approval");
    expect(sending).toEqual(options(modeGroup(target)));
    open("sending");
    const inputs = [...group().querySelectorAll("input")];
    expect(inputs.map((input) => input.type)).toEqual(["radio", "radio"]);
    expect(inputs.some((input) => input.disabled)).toBe(false);
    const hint = group().querySelector(".hint")!;
    expect(group().getAttribute("aria-describedby")).toBe(hint.id);
    expect(document.querySelector("dialog")).toBeNull();
  });

  it("is in the section that the offer to connect mail names", {
    timeout: 30_000,
  }, async () => {
    const { views, target, navigate, flushSync } = await start(
      "send_auto",
      "auto",
    );
    const { mail } = views.settings!.send;
    const name = /under "(.+)" in Settings\.$/.exec(mail)?.[1];
    navigate("/settings");
    flushSync();
    const heading = target.querySelector("#agent-title")!;
    expect(words(heading)).toBe(name);
    expect(
      heading.closest("section")!.querySelector("#sending"),
    ).not.toBeNull();
  });

  it("asks first, and Cancel, a click outside or Back write nothing", {
    timeout: 30_000,
  }, async () => {
    const { views, chosen, sent, press, button, settle } = await start(
      "mail_connected",
      "ask",
    );
    const { confirm } = views.settings!.send;

    // The dialog: the view's words, the act in the destructive style, and
    // Cancel focused.
    let dialog = press(GO_AHEAD)!;
    expect(dialog.open).toBe(true);
    expect(chosen()).toBe(ASK);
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
    dialog = press(GO_AHEAD)!;
    dialog.click();
    await settle();
    expect(document.querySelector("dialog")).toBeNull();

    press(GO_AHEAD);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await settle();
    expect(document.querySelector("dialog")).toBeNull();

    expect(sent()).toEqual([]);
    expect(views.settings?.send.mode).toBe("ask");
    expect(chosen()).toBe(ASK);
  });

  it("goes ahead once confirmed, the rest as shown", {
    timeout: 30_000,
  }, async () => {
    const { views, chosen, hint, sent, shown, press, button, settle } =
      await start("mail_connected", "ask");
    const before = shown();
    const asking = views.settings!.send.detail;
    press(GO_AHEAD);
    button(views.settings!.send.confirm.action).click();
    await settle();
    expect(sent()).toEqual([{ ...before, send: "auto" }]);
    await until(() => expect(chosen()).toBe(GO_AHEAD));
    expect(hint()).toBe(views.settings!.send.detail);
    expect(hint()).not.toBe(asking);
  });

  it("keeps what changed while it asked", { timeout: 30_000 }, async () => {
    const { views, dispatch, chosen, sent, shown, press, button, settle } =
      await start("mail_connected", "ask");
    press(GO_AHEAD);
    // Meanwhile, the memory turns over.
    const memory = !views.settings!.memory;
    dispatch({ ...shown(), memory });
    await until(() => expect(views.settings?.memory).toBe(memory));
    button(views.settings!.send.confirm.action).click();
    await settle();
    expect(sent().at(-1)).toEqual({ ...shown(), send: "auto", memory });
    await until(() => expect(chosen()).toBe(GO_AHEAD));
  });

  it("asks again at once, with no dialog", { timeout: 30_000 }, async () => {
    const { views, chosen, hint, sent, shown, press } = await start(
      "send_auto",
      "auto",
    );
    const before = shown();
    expect(hint()).toBe(views.settings!.send.detail);
    expect(press(ASK)).toBeNull();
    expect(sent()).toEqual([{ ...before, send: "ask" }]);
    await until(() => expect(views.settings?.send.mode).toBe("ask"));
    expect(chosen()).toBe(ASK);
    expect(hint()).toBe(views.settings!.send.detail);
  });
});

describe("the other agent settings, with sending going ahead", () => {
  it("leave it so as the mode changes, and it shows in either", {
    timeout: 30_000,
  }, async () => {
    const { views, target, flushSync, chosen, sent, shown, open } = await start(
      "send_auto",
      "auto",
    );
    const before = shown();
    expect(before.mode).toBe("auto");
    open("approval");
    radio(modeGroup(target), ASK).click();
    flushSync();
    expect(sent()).toEqual([{ ...before, mode: "ask" }]);
    expect(sent()[0]).toMatchObject({ send: "auto" });

    await until(() => expect(views.settings?.mode).toBe("ask"));
    open("sending");
    expect(chosen()).toBe(GO_AHEAD);
  });

  it("leave it so as the model changes", { timeout: 30_000 }, async () => {
    const { views, target, flushSync, sent, shown, open } = await start(
      "send_auto",
      "auto",
    );
    const before = shown();
    open("model");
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

  it("leave it so as the memory changes", { timeout: 30_000 }, async () => {
    const { target, flushSync, sent, shown, open } = await start(
      "send_auto",
      "auto",
    );
    const before = shown();
    open("memory");
    const memory = [...target.querySelectorAll("label.check")].find((label) =>
      words(label)?.startsWith("Remember across chats"),
    )!;
    memory.querySelector("input")!.click();
    flushSync();
    expect(sent()).toEqual([{ ...before, memory: !before.memory }]);
    expect(sent()[0]).toMatchObject({ send: "auto" });
  });
});
