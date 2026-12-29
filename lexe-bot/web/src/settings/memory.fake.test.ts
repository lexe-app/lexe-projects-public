// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario, Intent } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

/** The notes the fake seeds for "Cloud", as the list has them. */
const LISBON = "Visits Lisbon for three days in March.";
const FOOD = "Likes food and walking.";
/** Those it seeds for "Work laptop", with which this device isn't paired. */
const REPORTS = "Weekly reports go to team@example.com, as bullet points.";
const REPORT = "The weekly report starts from notes.md.";
const PLACEHOLDER =
  "Nothing yet. Your agent adds memories as it learns what matters, and " +
  "you can add one yourself.";
/** What a card says once its memory changed under the user's edit. */
const CHANGED = "This memory changed while you were editing.";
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
  const cards = (name: string) => [...block(name)!.querySelectorAll("li")];
  /** The texts of the cards at rest, in order. */
  const texts = (name: string) =>
    [...block(name)!.querySelectorAll("li p.text")].map(words);
  /** The lines of days under the cards' texts, in order. */
  const days = (name: string) =>
    [...block(name)!.querySelectorAll("li p.hint")].map(words);
  const field = (within: Element) => within.querySelector("textarea")!;
  const type = (within: Element, text: string) => {
    field(within).value = text;
    field(within).dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  const button = (within: Element, name: string) =>
    [...within.querySelectorAll("button")].find((b) => words(b) === name)!;
  const buttons = (within: Element) =>
    [...within.querySelectorAll("button")].map(words);
  const press = (within: Element, name: string) => {
    button(within, name).click();
    flushSync();
  };
  /** Waits for the button `name` in `within` to have focus. */
  const focused = (within: Element, name: string) =>
    until(() => expect(document.activeElement).toBe(button(within, name)));
  /** The lines around the cards. */
  const lines = (name: string) => {
    const list = block(name)!.querySelector("ul");
    return [...block(name)!.querySelectorAll("p")]
      .filter((p) => !list?.contains(p))
      .map(words);
  };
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
    cards,
    texts,
    days,
    field,
    type,
    button,
    buttons,
    press,
    focused,
    lines,
    dialog,
    answer,
  };
}

describe("what a home's agent remembers, in Settings on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("shows each home's notes as cards, with who changed them", {
    timeout: 30_000,
  }, async () => {
    const { block, cards, texts, days, buttons, lines } = await start();
    const DAY = "[A-Z][a-z]{2} \\d{1,2}, \\d{4}";
    const one = expect.stringMatching(new RegExp(`^Added ${DAY}$`));
    const both = expect.stringMatching(
      new RegExp(`^Added ${DAY} · Last came up ${DAY}$`),
    );
    const about = (name: string) => [
      "Your agent keeps these memories from one chat to the next. Every " +
        `new chat on ${name} starts with them.`,
      expect.stringMatching(/^Changed by your agent at .*[AP]M$/),
      "A chat keeps the memory it started with, so changes show only in new " +
        "chats.",
    ];

    expect(words(block("Cloud")!.querySelector("h4"))).toBe(
      "What your agent remembers",
    );
    expect(texts("Cloud")).toEqual([LISBON, FOOD]);
    expect(days("Cloud")).toEqual([both, one]);
    expect(lines("Cloud")).toEqual(about("Cloud"));
    // The laptop's too, though this device isn't paired with it.
    expect(texts("Work laptop")).toEqual([REPORTS, REPORT]);
    expect(days("Work laptop")).toEqual([one, one]);
    expect(lines("Work laptop")).toEqual(about("Work laptop"));

    for (const name of ["Cloud", "Work laptop"]) {
      for (const card of cards(name)) {
        expect(buttons(card)).toEqual(["Edit", "Delete"]);
      }
      expect(buttons(block(name)!)).toEqual([
        "Add a memory",
        "Edit",
        "Delete",
        "Edit",
        "Delete",
        "Clear",
      ]);
    }
  });

  it("shows no days for notes that have none", {
    timeout: 30_000,
  }, async () => {
    const { texts, days } = await start("memory_undated");
    expect(texts("Cloud")).toHaveLength(5);
    expect(days("Cloud")).toEqual([]);
  });

  it("shows the placeholder, and no Clear, for one never written", {
    timeout: 30_000,
  }, async () => {
    const { block, cards, buttons, press, lines } = await start("memory_empty");
    expect(cards("Cloud")).toEqual([]);
    expect(lines("Cloud")).toEqual([
      "Your agent keeps these memories from one chat to the next. Every " +
        "new chat on Cloud starts with them.",
      PLACEHOLDER,
      "A chat keeps the memory it started with, so changes show only in new " +
        "chats.",
    ]);
    expect(buttons(block("Cloud")!)).toEqual(["Add a memory"]);

    // The new note's card stands in the placeholder's place.
    press(block("Cloud")!, "Add a memory");
    expect(cards("Cloud")).toHaveLength(1);
    expect(lines("Cloud")).not.toContain(PLACEHOLDER);
  });

  it("saves a note's edit, or cancels it", { timeout: 30_000 }, async () => {
    const app = await start();
    const { sent, memory, cards, texts, field, type, buttons, press } = app;
    const { views, flushSync, focused, lines } = app;
    const cloud = views.homes.find((h) => h.name === "Cloud")!.id;
    const { id } = memory("Cloud").entries[1];
    const food = cards("Cloud")[1];

    press(food, "Edit");
    expect(field(food).value).toBe(FOOD);
    expect(document.activeElement).toBe(field(food));
    expect(field(food).selectionStart).toBe(FOOD.length);
    expect(buttons(food)).toEqual(["Save", "Cancel"]);
    type(food, "Likes tea.");
    press(food, "Cancel");
    expect(texts("Cloud")).toEqual([LISBON, FOOD]);
    expect(buttons(food)).toEqual(["Edit", "Delete"]);
    await focused(food, "Edit");
    expect(sent("change_memory_entry")).toEqual([]);

    press(food, "Edit");
    type(food, "  Likes food, walking and tea.\n");
    press(food, "Save");
    const text = "Likes food, walking and tea.";
    expect(sent("change_memory_entry")).toEqual([
      { kind: "change_memory_entry", home: cloud, id, text },
    ]);
    // It came up now, so it is first; its card is the same one.
    await until(() => {
      flushSync();
      expect(texts("Cloud")).toEqual([text, LISBON]);
    });
    expect(cards("Cloud")[0]).toBe(food);
    expect(buttons(food)).toEqual(["Edit", "Delete"]);
    await focused(food, "Edit");
    expect(lines("Cloud")).toContainEqual(
      expect.stringMatching(/^Changed by you at /),
    );
  });

  it("sends nothing for an edit that changes nothing, or a blank one", {
    timeout: 30_000,
  }, async () => {
    const { sent, cards, texts, field, type, button, press } = await start();
    const [lisbon] = cards("Cloud");
    press(lisbon, "Edit");
    type(lisbon, " \n ");
    expect(button(lisbon, "Save").disabled).toBe(true);
    press(lisbon, "Save");
    expect(field(lisbon).value).toBe(" \n ");

    type(lisbon, `${LISBON}\n`);
    expect(button(lisbon, "Save").disabled).toBe(false);
    press(lisbon, "Save");
    expect(texts("Cloud")).toEqual([LISBON, FOOD]);
    expect(sent("change_memory_entry")).toEqual([]);
  });

  it("adds a note", { timeout: 30_000 }, async () => {
    const app = await start();
    const { block, sent, cards, texts, field, type, button, buttons } = app;
    const { views, flushSync, press, focused } = app;
    const home = views.homes.find((h) => h.name === "Cloud")!.id;
    const cloud = block("Cloud")!;

    press(cloud, "Add a memory");
    expect(cards("Cloud")).toHaveLength(3);
    const [added] = cards("Cloud");
    expect(field(added).value).toBe("");
    expect(document.activeElement).toBe(field(added));
    expect(buttons(added)).toEqual(["Save", "Cancel"]);
    expect(button(added, "Save").disabled).toBe(true);
    expect(button(cloud, "Add a memory").disabled).toBe(true);
    press(added, "Cancel");
    expect(cards("Cloud")).toHaveLength(2);
    await focused(cloud, "Add a memory");

    // One that says what another says is a note of its own.
    press(cloud, "Add a memory");
    type(cards("Cloud")[0], ` ${FOOD}`);
    press(cards("Cloud")[0], "Save");
    expect(sent("add_memory_entry")).toEqual([
      { kind: "add_memory_entry", home, text: FOOD },
    ]);
    await until(() => {
      flushSync();
      expect(texts("Cloud")).toEqual([FOOD, LISBON, FOOD]);
      expect(cards("Cloud")).toHaveLength(3);
    });
    expect(button(cloud, "Add a memory").disabled).toBe(false);
    await focused(cloud, "Add a memory");
  });

  it("deletes a note once the user confirms", {
    timeout: 30_000,
  }, async () => {
    const app = await start();
    const { views, flushSync, sent, memory, cards, texts, press } = app;
    const { dialog, answer } = app;
    const home = views.homes.find((h) => h.name === "Cloud")!.id;
    const { id } = memory("Cloud").entries[0];
    const plain = "New chats on Cloud start without it.";
    const erased =
      `${plain} The memory is erased from your devices and our servers. ` +
      "Deleting can't be undone. Chats you already have keep what they " +
      "started with.";
    for (const [entries, body] of [
      [false, plain],
      [true, erased],
    ] as const) {
      const session = views.session;
      if (session?.kind !== "ready") throw new Error("Not signed in");
      const account = { ...session.account, erases_entries: entries };
      views.session = { ...session, account };
      press(cards("Cloud")[0], "Delete");
      expect(words(dialog()?.querySelector("h2"))).toBe("Delete this memory?");
      expect(words(dialog()?.querySelector("p"))).toBe(body);
      await answer("Cancel");
    }
    expect(sent("remove_memory_entry")).toEqual([]);
    expect(texts("Cloud")).toEqual([LISBON, FOOD]);

    press(cards("Cloud")[0], "Delete");
    await answer("Delete");
    expect(sent("remove_memory_entry")).toEqual([
      { kind: "remove_memory_entry", home, id },
    ]);
    await until(() => {
      flushSync();
      expect(texts("Cloud")).toEqual([FOOD]);
    });
  });

  it("keeps the text of a note that the full memory refuses", {
    timeout: 30_000,
  }, async () => {
    const app = await start("memory_full");
    const { block, sent, memory, cards, field, type, button, press } = app;
    const cloud = block("Cloud")!;
    expect(words(cloud.querySelector(".count"))).toBe("8,000 of 8,000");
    const count = memory("Cloud").entries.length;
    // What a note there says already, which doesn't make it the new one.
    const text = `${memory("Cloud").entries[1].text} `;

    press(cloud, "Add a memory");
    const [added] = cards("Cloud");
    type(added, text);
    press(added, "Save");
    expect(sent("add_memory_entry")).toHaveLength(1);
    await app.shows("Memory holds at most 8,000 bytes, and with this");
    expect(cards("Cloud")[0]).toBe(added);
    expect(field(added).value).toBe(text);
    expect(button(added, "Save").disabled).toBe(false);
    expect(memory("Cloud").entries).toHaveLength(count);
  });

  it("keeps what is typed after a refusal as the note comes to the text sent", {
    timeout: 30_000,
  }, async () => {
    const app = await start("memory_full");
    const { views, dispatch, flushSync, shows, sent, memory } = app;
    const { cards, field, type, buttons, press } = app;
    const home = views.homes.find((h) => h.name === "Cloud")!.id;
    const [note, other] = memory("Cloud").entries;
    const [card] = cards("Cloud");
    const longer = `${note.text} So it is.`;
    const typed = `${note.text} So it was.`;
    press(card, "Edit");
    type(card, longer);
    press(card, "Save");
    expect(sent("change_memory_entry")).toHaveLength(1);
    await shows("Memory holds at most 8,000 bytes, and with this");
    type(card, typed);

    // Another writer makes room, and gives the note the text refused here.
    dispatch({ kind: "remove_memory_entry", home, id: other.id });
    dispatch({ kind: "change_memory_entry", home, id: note.id, text: longer });
    await until(() => {
      const now = memory("Cloud").entries.find((e) => e.id === note.id);
      expect(now?.text).toBe(longer);
    });
    await until(() => {
      flushSync();
      expect(words(card.querySelector(".callout p"))).toBe(CHANGED);
    });
    expect(field(card).value).toBe(typed);
    expect(buttons(card)).toEqual(["Show the new text", "Save", "Cancel"]);
  });

  it("keeps the text of an edit that an unpaired home refuses", {
    timeout: 30_000,
  }, async () => {
    const app = await start();
    const { shows, sent, memory, cards, field, type, buttons, press } = app;
    const [reports] = cards("Work laptop");
    press(reports, "Edit");
    type(reports, "Reports are weekly.");
    press(reports, "Save");
    expect(sent("change_memory_entry")).toHaveLength(1);
    await shows("Pair this device with Work laptop first.");
    expect(field(reports).value).toBe("Reports are weekly.");
    expect(buttons(reports)).toEqual(["Save", "Cancel"]);
    expect(memory("Work laptop").entries[0].text).toBe(REPORTS);
  });

  it("clears once the user confirms", { timeout: 30_000 }, async () => {
    const app = await start();
    const { views, flushSync, block, sent, cards, texts, buttons } = app;
    const { press, dialog, answer } = app;
    const home = views.homes.find((h) => h.name === "Cloud")!.id;
    const cloud = block("Cloud")!;

    press(cloud, "Clear");
    expect(words(dialog()?.querySelector("h2"))).toBe(
      "Clear what your agent remembers on Cloud?",
    );
    expect(words(dialog()?.querySelector("p"))).toBe(
      "New chats on Cloud start without the memory.",
    );
    await answer("Cancel");
    expect(sent("set_memory")).toEqual([]);
    expect(texts("Cloud")).toEqual([LISBON, FOOD]);

    press(cloud, "Clear");
    await answer("Clear");
    expect(sent("set_memory")).toEqual([
      { kind: "set_memory", home, text: "" },
    ]);
    await until(() => {
      flushSync();
      expect(cards("Cloud")).toEqual([]);
    });
    expect(buttons(cloud)).toEqual(["Add a memory"]);
  });

  it("says the earlier versions are erased only while lexe.bot erases notes", {
    timeout: 30_000,
  }, async () => {
    const { views, block, sent, press, dialog, answer } = await start();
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
      press(block("Cloud")!, "Clear");
      expect(words(dialog()?.querySelector("p"))).toBe(body);
      await answer("Cancel");
    }
    expect(sent("set_memory")).toEqual([]);
  });

  it("keeps the user's edit as the note changes under it", {
    timeout: 30_000,
  }, async () => {
    const app = await start();
    const { dispatch, flushSync, memory, cards, texts, field } = app;
    const { type, buttons, press, answer, views } = app;
    const home = views.homes.find((h) => h.name === "Cloud")!.id;
    const { id } = memory("Cloud").entries[1];
    const change = (text: string) =>
      dispatch({ kind: "change_memory_entry", home, id, text });
    const food = cards("Cloud")[1];
    const notice = () => words(food.querySelector(".callout p"));
    const mine = `${FOOD} Drinks tea.`;
    press(food, "Edit");
    type(food, mine);

    // Another note's change is none of this card's, which keeps its focus.
    const lisbon = memory("Cloud").entries[0].id;
    const text = "Visits Porto.";
    dispatch({ kind: "change_memory_entry", home, id: lisbon, text });
    await until(() => {
      flushSync();
      expect(texts("Cloud")).toEqual([text]);
    });
    expect(notice()).toBeUndefined();

    change("Likes swimming.");
    await until(() => {
      flushSync();
      expect(notice()).toBe(CHANGED);
    });
    await until(() => expect(document.activeElement).toBe(field(food)));
    expect(field(food).value).toBe(mine);
    expect(buttons(food)).toEqual(["Show the new text", "Save", "Cancel"]);

    // Showing the new text asks first; kept edits stay.
    press(food, "Show the new text");
    await answer("Cancel");
    expect(field(food).value).toBe(mine);
    press(food, "Show the new text");
    await answer("Drop edits");
    expect(words(food.querySelector("p.text"))).toBe("Likes swimming.");
    expect(notice()).toBeUndefined();

    // Saved over the other's, the user's text wins.
    press(food, "Edit");
    type(food, mine);
    change("Likes hiking.");
    await until(() => {
      flushSync();
      expect(notice()).toBeDefined();
    });
    press(food, "Save");
    await until(() => {
      flushSync();
      expect(texts("Cloud")[0]).toBe(mine);
    });
    expect(notice()).toBeUndefined();
  });

  it("stays editable with memory off, which the switch turns", {
    timeout: 30_000,
  }, async () => {
    const app = await start("memory_off");
    const { views, target, flushSync, sent, lines, texts, cards, type } = app;
    const { buttons, press } = app;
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
    expect(box().checked).toBe(false);
    expect(lines("Cloud")[0]).toContain(OFF);
    expect(lines("Work laptop")[0]).toContain(OFF);
    expect(texts("Cloud")).toEqual([LISBON, FOOD]);
    const [lisbon] = cards("Cloud");
    press(lisbon, "Edit");
    type(lisbon, "Edited while off");
    expect(buttons(lisbon)).toEqual(["Save", "Cancel"]);
    press(lisbon, "Save");
    await until(() => {
      flushSync();
      expect(texts("Cloud")).toEqual(["Edited while off", FOOD]);
    });

    box().click();
    flushSync();
    expect(sent("set_settings").at(-1)).toMatchObject({ memory: true });
    await until(() => expect(views.settings?.memory).toBe(true));
    await until(() => {
      flushSync();
      expect(lines("Cloud")[0]).not.toContain(OFF);
    });

    box().click();
    flushSync();
    expect(sent("set_settings").at(-1)).toMatchObject({ memory: false });
    await until(() => expect(views.settings?.memory).toBe(false));
    await until(() => {
      flushSync();
      expect(lines("Cloud")[0]).toContain(OFF);
    });
  });
});
