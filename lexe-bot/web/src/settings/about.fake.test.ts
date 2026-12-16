// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Intent } from "../../wasm/lexe_bot_wasm.js";
import { LOCAL_TZ } from "../lib/format";
import { startApp, until } from "../test/app";
import { sizeMessageList } from "../test/list";
import { city } from "./about";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

sizeMessageList();

const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

afterEach(() => vi.restoreAllMocks());

/**
 * The app on the fake, signed in, at `path`, once the account's settings
 * have come: About you's section and its controls, and the intents sent
 * since.
 */
async function start(path = "/settings") {
  const app = await startApp("signed_in", path);
  const { views, target, flushSync } = app;
  await until(() => expect(views.settings).not.toBeNull());
  flushSync();

  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  const intents = vi.spyOn(Client.prototype, "dispatch");
  const sent = () =>
    intents.mock.calls
      .map(([intent]) => intent as Intent)
      .filter((intent) => intent.kind === "set_about");
  const about = () => views.settings!.about;
  const section = () =>
    target.querySelector<HTMLElement>("[aria-labelledby=about-title]");
  const field = () => section()!.querySelector<HTMLInputElement>("input")!;
  const type = (name: string) => {
    field().value = name;
    field().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  const leave = () => {
    field().dispatchEvent(new FocusEvent("blur"));
    flushSync();
  };
  const radio = (label: string) =>
    [...section()!.querySelectorAll("label.radio")]
      .find((l) => words(l)?.startsWith(label))!
      .querySelector("input")!;
  const select = () => section()!.querySelector("select");
  const lines = () => [...section()!.querySelectorAll("p")].map(words);
  return {
    ...app,
    sent,
    about,
    section,
    field,
    type,
    leave,
    radio,
    select,
    lines,
  };
}

describe("About you, in Settings on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("starts with neither set", { timeout: 30_000 }, async () => {
    const { section, field, radio, select, lines } = await start();
    expect(words(section()?.querySelector("h2"))).toBe("About you");
    expect(lines()).toEqual([
      "Your agent goes by these in every chat. You can also tell it to " +
        "change them.",
    ]);
    expect(field().value).toBe("");
    expect(field().placeholder).toBe("What should your agent call you?");
    expect(words(radio("Same").closest("label"))).toBe(
      `Same as my device (${city(LOCAL_TZ)} now)`,
    );
    expect(radio("Same").checked).toBe(true);
    expect(select()).toBeNull();
  });

  it("saves the name on leaving the field or Enter, on one line", {
    timeout: 30_000,
  }, async () => {
    const { sent, about, field, type, leave, lines } = await start();

    type("  Robert \t Lee ");
    expect(sent()).toEqual([]);
    leave();
    expect(sent()).toEqual([
      { kind: "set_about", field: { kind: "name", name: "Robert Lee" } },
    ]);
    await until(() => expect(about().name).toBe("Robert Lee"));
    await until(() => expect(lines()).toContain("Name saved"));
    expect(field().value).toBe("Robert Lee");
    expect(about().name_changed?.by).toBe("user");

    // Leaving again saves nothing; typing hides what was saved.
    leave();
    expect(sent()).toHaveLength(1);
    type("Rob");
    expect(lines()).not.toContain("Name saved");
    field().dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await until(() => expect(about().name).toBe("Rob"));
    expect(sent()).toHaveLength(2);

    // An empty field clears it.
    type("");
    leave();
    await until(() => expect(about().name).toBeNull());
    expect(field().value).toBe("");
  });

  it("counts from 80% on, and won't save past the limit", {
    timeout: 30_000,
  }, async () => {
    const { sent, section, field, type, leave } = await start();
    const count = () => words(section()!.querySelector(".count"));

    type("a".repeat(47));
    expect(count()).toBeUndefined();
    type("a".repeat(48));
    expect(count()).toBe("48 of 60");
    const long = "a".repeat(61);
    type(long);
    expect(count()).toBe("61 of 60, 1 over");
    expect(field().getAttribute("aria-invalid")).toBe("true");
    leave();
    expect(sent()).toEqual([]);
    // What the user typed stays whole.
    expect(field().value).toBe(long);
  });

  it("saves the time zone as it is picked", { timeout: 30_000 }, async () => {
    const { flushSync, sent, about, radio, select, lines } = await start();

    radio("One I choose").click();
    flushSync();
    expect(sent().at(-1)).toEqual({
      kind: "set_about",
      field: { kind: "tz", tz: LOCAL_TZ },
    });
    await until(() => expect(about().tz).toBe(LOCAL_TZ));
    await until(() => {
      flushSync();
      expect(select()?.value).toBe(LOCAL_TZ);
    });
    expect(select()?.getAttribute("aria-label")).toBe("Time zone");
    expect(lines()).toContain("Time zone saved");

    select()!.value = "Asia/Tokyo";
    select()!.dispatchEvent(new Event("change", { bubbles: true }));
    await until(() => expect(about().tz).toBe("Asia/Tokyo"));
    expect(words(select()!.selectedOptions[0])).toBe("Tokyo");

    radio("Same").click();
    flushSync();
    await until(() => expect(about().tz).toBeNull());
    await until(() => {
      flushSync();
      expect(select()).toBeNull();
    });
    expect(radio("Same").checked).toBe(true);
  });

  it("shows a zone this browser doesn't know by its name", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, flushSync, about, select } = await start();
    dispatch({ kind: "set_about", field: { kind: "tz", tz: "Mars/Base" } });
    await until(() => expect(about().tz).toBe("Mars/Base"));
    await until(() => {
      flushSync();
      expect(select()?.value).toBe("Mars/Base");
    });
    expect(words(select()!.selectedOptions[0])).toBe("Mars/Base");
  });

  it("keeps the user's edit as the agent changes the name", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, flushSync, about, field, type, leave, lines } =
      await start();
    type("Nicky");

    // The fake's agent takes "call me" to set the name.
    dispatch({
      kind: "send",
      chat: null,
      text: "Call me Robert",
      model: null,
    });
    await until(() => expect(about().name).toBe("Robert"));
    await until(() => {
      flushSync();
      expect(lines().at(-1)).toMatch(
        /^Your agent changed the name today at .*[AP]M\.$/,
      );
    });
    expect(field().value).toBe("Nicky");

    // Saved, the user's name wins.
    leave();
    await until(() => expect(about().name).toBe("Nicky"));
    await until(() => {
      flushSync();
      expect(lines().at(-1)).toBe("Name saved");
    });
  });

  it("is linked from the agent's call in a chat", {
    timeout: 30_000,
  }, async () => {
    const { target, shows, flushSync, about } = await start("/");
    const box =
      target.querySelector<HTMLTextAreaElement>(".composer textarea")!;
    box.value = "Call me Robert, time zone Asia/Tokyo";
    box.dispatchEvent(new Event("input", { bubbles: true }));
    box.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    await shows("Changed your details");
    expect(about()).toMatchObject({ name: "Robert", tz: "Asia/Tokyo" });

    const link = [...target.querySelectorAll("a")].find(
      (a) => words(a) === "About you",
    )!;
    link.click();
    await until(() => {
      flushSync();
      expect(location.pathname).toBe("/settings");
      expect(document.activeElement?.id).toBe("about-title");
    });
    const section = document.activeElement!.closest("section")!;
    expect(section.querySelector("input")!.value).toBe("Robert");
  });
});
