// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario, Intent } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

/** The fake's seeded memory of "Cloud", which its agent wrote. */
const CLOUD = "Likes food and walking.\nVisits Lisbon for three days in March.";
/** Its memory of "Work laptop". */
const LAPTOP =
  "The weekly report starts from notes.md.\n" +
  "Weekly reports go to team@example.com, as bullet points.";
const PLACEHOLDER =
  "Nothing yet. Your agent adds to the memory as it learns what matters, and " +
  "you can write here yourself.";
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

afterEach(() => vi.restoreAllMocks());

/**
 * Settings on the fake in `scenario`, once each home's memory block shows: a
 * home's block and its controls, the dialog, and the intents sent since.
 */
async function start(scenario: FakeScenario = "signed_in") {
  const app = await startApp(scenario, "/settings/homes");
  const { views, target, flushSync } = app;
  const block = (name: string) => {
    const home = views.homes.find((h) => h.name === name);
    return target.querySelector<HTMLElement>(`#memory-${home?.id}`);
  };
  await until(() => {
    flushSync();
    expect(block("Cloud")).not.toBeNull();
    expect(block("Work laptop")).not.toBeNull();
  });

  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  const intents = vi.spyOn(Client.prototype, "dispatch");
  const sent = (kind: Intent["kind"]) =>
    intents.mock.calls
      .map(([intent]) => intent as Intent)
      .filter((intent) => intent.kind === kind);
  const memory = (name: string) =>
    views.homes.find((h) => h.name === name)!.memory;
  const field = (name: string) => block(name)!.querySelector("textarea")!;
  const type = (name: string, text: string) => {
    field(name).value = text;
    field(name).dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  const buttons = (name: string) =>
    [...block(name)!.querySelectorAll("button")].map(words);
  const press = (name: string, button: string) => {
    [...block(name)!.querySelectorAll("button")]
      .find((b) => words(b) === button)!
      .click();
    flushSync();
  };
  const lines = (name: string) =>
    [...block(name)!.querySelectorAll("p")].map(words);
  const dialog = () => document.querySelector("dialog");
  /** Answers the dialog with its button `name`, and lets the page see it. */
  const answer = async (name: string) => {
    [...dialog()!.querySelectorAll("button")]
      .find((b) => words(b) === name)!
      .click();
    await new Promise((resolve) => setTimeout(resolve));
    flushSync();
  };
  return {
    ...app,
    block,
    sent,
    memory,
    field,
    type,
    buttons,
    press,
    lines,
    dialog,
    answer,
  };
}

describe("what a home's agent remembers, in Settings on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("shows each home's, with who changed it", {
    timeout: 30_000,
  }, async () => {
    const { block, field, buttons, lines } = await start();
    const cloud = block("Cloud")!;
    expect(words(cloud.querySelector("h4"))).toBe("What your agent remembers");
    expect(field("Cloud").value).toBe(CLOUD);
    expect(lines("Cloud")).toEqual([
      "Your agent keeps this text from one chat to the next. Every new " +
        "chat on Cloud starts with this text.",
      expect.stringMatching(/^Changed by your agent at .*[AP]M$/),
      "A chat keeps the memory it started with, so changes show only in new " +
        "chats.",
    ]);
    // Nothing to save until the text changes.
    expect(buttons("Cloud")).toEqual(["Clear"]);

    expect(field("Work laptop").value).toBe(LAPTOP);
    expect(lines("Work laptop")).toEqual([
      "Your agent keeps this text from one chat to the next. Every new " +
        "chat on Work laptop starts with this text.",
      expect.stringMatching(/^Changed by your agent at .*[AP]M$/),
      "A chat keeps the memory it started with, so changes show only in new " +
        "chats.",
    ]);
    expect(buttons("Work laptop")).toEqual(["Clear"]);
  });

  it("shows the placeholder, and no Clear, for one never written", {
    timeout: 30_000,
  }, async () => {
    const { field, buttons, lines } = await start("memory_empty");
    expect(field("Cloud").value).toBe("");
    expect(field("Cloud").placeholder).toBe(PLACEHOLDER);
    expect(lines("Cloud")).toEqual([
      "Your agent keeps this text from one chat to the next. Every new " +
        "chat on Cloud starts with this text.",
      "A chat keeps the memory it started with, so changes show only in new " +
        "chats.",
    ]);
    expect(buttons("Cloud")).toEqual([]);
  });

  it("saves an edit as the user's, or cancels it", {
    timeout: 30_000,
  }, async () => {
    const { views, sent, memory, field, type, buttons, press, lines } =
      await start();
    const cloud = views.homes.find((h) => h.name === "Cloud")!.id;

    type("Cloud", `${CLOUD}\nDrinks tea.`);
    expect(buttons("Cloud")).toEqual(["Clear", "Save", "Cancel"]);
    press("Cloud", "Cancel");
    expect(field("Cloud").value).toBe(CLOUD);
    expect(buttons("Cloud")).toEqual(["Clear"]);
    expect(sent("set_memory")).toEqual([]);

    // Typing back to what is kept is no edit.
    type("Cloud", `${CLOUD}!`);
    type("Cloud", CLOUD);
    expect(buttons("Cloud")).toEqual(["Clear"]);

    type("Cloud", `${CLOUD}\nDrinks tea.`);
    press("Cloud", "Save");
    const text = `${CLOUD}\nDrinks tea.`;
    expect(sent("set_memory")).toEqual([
      { kind: "set_memory", home: cloud, text },
    ]);
    await until(() => expect(memory("Cloud").text).toBe(text));
    await until(() => expect(buttons("Cloud")).toEqual(["Clear"]));
    expect(field("Cloud").value).toBe(text);
    expect(lines("Cloud")[1]).toMatch(/^Changed by you at /);
  });

  it("counts from 80% on, and won't save past the limit", {
    timeout: 30_000,
  }, async () => {
    const { block, sent, field, type, buttons, press } = await start();
    const count = () => words(block("Work laptop")!.querySelector(".count"));
    const save = () =>
      [...block("Work laptop")!.querySelectorAll("button")].find(
        (b) => words(b) === "Save",
      )!;

    type("Work laptop", "a".repeat(6_399));
    expect(count()).toBeUndefined();
    // Bytes, as the core counts them: "é" is two.
    type("Work laptop", `${"a".repeat(7_410)}é`);
    expect(count()).toBe("7,412 of 8,000");
    expect(save().disabled).toBe(false);

    const long = "a".repeat(8_123);
    type("Work laptop", long);
    expect(count()).toBe("8,123 of 8,000, 123 over");
    expect(save().disabled).toBe(true);
    press("Work laptop", "Save");
    expect(sent("set_memory")).toEqual([]);
    // What the user typed stays whole.
    expect(field("Work laptop").value).toBe(long);
    expect(buttons("Work laptop")).toEqual(["Clear", "Save", "Cancel"]);
  });

  it("clears once the user confirms", { timeout: 30_000 }, async () => {
    const { views, sent, memory, field, buttons, press, dialog, answer } =
      await start();
    const cloud = views.homes.find((h) => h.name === "Cloud")!.id;

    press("Cloud", "Clear");
    expect(words(dialog()?.querySelector("h2"))).toBe(
      "Clear what your agent remembers on Cloud?",
    );
    expect(words(dialog()?.querySelector("p"))).toBe(
      "New chats on Cloud start without the memory.",
    );
    await answer("Cancel");
    expect(sent("set_memory")).toEqual([]);
    expect(field("Cloud").value).toBe(CLOUD);

    press("Cloud", "Clear");
    await answer("Clear");
    expect(sent("set_memory")).toEqual([
      { kind: "set_memory", home: cloud, text: "" },
    ]);
    await until(() => expect(memory("Cloud").text).toBe(""));
    await until(() => expect(buttons("Cloud")).toEqual([]));
    expect(field("Cloud").value).toBe("");
  });

  it("says the earlier versions are erased only while lexe.bot erases notes", {
    timeout: 30_000,
  }, async () => {
    const { views, sent, press, dialog, answer } = await start();
    const plain = "New chats on Cloud start without the memory.";
    const erased =
      `${plain} The memory's earlier versions are erased from your devices ` +
      "and our servers. Clearing can't be undone. Chats you already have " +
      "keep what they started with.";
    for (const [entries, body] of [
      [false, plain],
      [true, erased],
    ] as const) {
      const session = views.session;
      if (session?.kind !== "ready") throw new Error("Not signed in");
      const account = {
        ...session.account,
        erases: true,
        erases_entries: entries,
      };
      views.session = { ...session, account };
      press("Cloud", "Clear");
      expect(words(dialog()?.querySelector("p"))).toBe(body);
      await answer("Cancel");
    }
    expect(sent("set_memory")).toEqual([]);
  });

  it("keeps the user's edits as the agent changes it", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, block, memory, field, type, press, lines, answer } =
      await start();
    const notice = () => block("Cloud")!.querySelector(".callout");
    const mine = `${CLOUD}\nDrinks tea.`;
    type("Cloud", mine);

    // The fake's agent keeps a message with "remember" in it.
    dispatch({
      kind: "send",
      chat: null,
      text: "Remember I swim",
      model: null,
    });
    await until(() => expect(memory("Cloud").text).toContain("I swim"));
    await until(() =>
      expect(words(notice()?.querySelector("p"))).toBe(
        "Your agent changed the memory while you were editing.",
      ),
    );
    expect(field("Cloud").value).toBe(mine);
    expect(lines("Cloud")).toContain(
      "Your agent changed the memory while you were editing.",
    );

    // Showing the agent's text asks first; kept edits stay.
    press("Cloud", "Show the new text");
    await answer("Cancel");
    expect(field("Cloud").value).toBe(mine);
    press("Cloud", "Show the new text");
    await answer("Drop edits");
    expect(field("Cloud").value).toBe(memory("Cloud").text);
    expect(notice()).toBeNull();

    // Saved over the agent's, the user's text wins.
    type("Cloud", mine);
    dispatch({
      kind: "send",
      chat: null,
      text: "Remember I run",
      model: null,
    });
    await until(() => expect(memory("Cloud").text).toContain("I run"));
    await until(() => expect(notice()).not.toBeNull());
    press("Cloud", "Save");
    await until(() => expect(memory("Cloud").text).toBe(mine));
    await until(() => expect(notice()).toBeNull());
    expect(field("Cloud").value).toBe(mine);
  });

  it("stays editable with memory off, which the switch turns", {
    timeout: 30_000,
  }, async () => {
    const { views, target, flushSync, sent, lines, type, buttons } =
      await start();
    const OFF = "Memory is off.";
    const box = () => {
      const label = [...target.querySelectorAll("label.check")].find((l) =>
        words(l)?.startsWith("Remember across chats"),
      )!;
      return label.querySelector("input")!;
    };
    expect(words(box().closest("label"))).toBe(
      "Remember across chats When this setting is off, new chats start " +
        "without the memory, and your agent adds nothing to the memory. The " +
        "memory stays until you clear it.",
    );
    expect(box().checked).toBe(true);
    expect(lines("Cloud")[0]).not.toContain(OFF);

    box().click();
    flushSync();
    expect(sent("set_settings").at(-1)).toMatchObject({ memory: false });
    await until(() => expect(views.settings?.memory).toBe(false));
    await until(() => {
      flushSync();
      expect(lines("Cloud")[0]).toContain(OFF);
    });
    expect(lines("Work laptop")[0]).toContain(OFF);
    expect(box().checked).toBe(false);
    type("Cloud", "Edited while off");
    expect(buttons("Cloud")).toEqual(["Clear", "Save", "Cancel"]);

    box().click();
    flushSync();
    expect(sent("set_settings").at(-1)).toMatchObject({ memory: true });
    await until(() => expect(views.settings?.memory).toBe(true));
    await until(() => {
      flushSync();
      expect(lines("Cloud")[0]).not.toContain(OFF);
    });
  });
});
