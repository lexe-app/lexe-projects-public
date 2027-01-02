// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ChatSummary,
  Client,
  HomeView,
  RoutineView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import * as client from "../lib/client";
import { LOCAL_TZ } from "../lib/format";
import { connect, views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import { selects } from "../test/select";
import { turns } from "../test/turns";
import Routines from "./Routines.svelte";
import RoutinesPage from "./RoutinesPage.svelte";

const sent: Record<string, unknown>[] = [];
connect({
  subscribe() {},
  dispatch: (intent: Record<string, unknown>) => sent.push(intent),
} as unknown as Client);

beforeEach(() => {
  views.homes = [
    { id: "cloud", name: "Cloud", selected: true },
    { id: "laptop", name: "Work laptop", selected: false },
  ] as HomeView[];
  views.chats = [
    { id: "notes", home: "laptop", title: "Notes" },
  ] as ChatSummary[];
});
afterEach(() => {
  vi.restoreAllMocks();
  sent.length = 0;
  views.routines = [];
  views.settings = null;
});

/** A routine on the laptop, which the form wouldn't choose for a new one. */
function routine(change: Partial<RoutineView> = {}): RoutineView {
  return {
    id: "r",
    home: "laptop",
    schedule: { kind: "cron", expr: "30 7 * * 1-5", tz: LOCAL_TZ },
    prompt: "Water the plants",
    name: null,
    posts: { kind: "chat", id: "notes" },
    chat_deleted: false,
    enabled: false,
    done: false,
    auto: true,
    pending: false,
    running: false,
    last_run: null,
    waiting: null,
    missed: null,
    waits_for_device: false,
    ...change,
  };
}

/** `e`'s words, each run of white space one space. */
const text = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

describe("a routine's row", () => {
  it("is titled by its prompt, and reads its schedule in words, a custom one's as code", () => {
    const custom = { kind: "cron", expr: "*/7 * * * *", tz: LOCAL_TZ } as const;
    views.routines = [
      routine(),
      routine({ id: "s", prompt: "Check the feed", schedule: custom }),
    ];
    const { target } = render(RoutinesPage, {});
    const rows = [...target.querySelectorAll(".routine")];
    expect(rows.map((row) => text(row.querySelector(".title")))).toEqual([
      "Water the plants",
      "Check the feed",
    ]);
    expect(target.querySelector(".prompt")).toBeNull();
    const [daily, other] = rows.map((row) => row.querySelector(".when"));
    expect(text(daily)).toMatch(
      /^Weekdays at 7:30 AM · on Work laptop, in Notes/,
    );
    expect(text(other)).toMatch(
      /^Custom schedule \*\/7 \* \* \* \* · on Work laptop, in Notes/,
    );
    expect(text(other?.querySelector("code"))).toBe("*/7 * * * *");
    expect(text(other)).not.toMatch(/[`'"“”]/);
  });

  it("is titled by its name, with its prompt under it", () => {
    views.routines = [routine({ name: "Plants" })];
    const { target } = render(RoutinesPage, {});
    expect(text(target.querySelector(".routine .title"))).toBe("Plants");
    expect(text(target.querySelector(".title + .prompt"))).toBe(
      "Water the plants",
    );
  });

  it("says when one that ran once ran, with its day, and has no switch", () => {
    // This year's, so it reads without its year.
    const at = new Date(new Date().getFullYear(), 11, 3, 1, 32).getTime();
    const once = { kind: "at", at } as const;
    views.routines = [
      routine({ schedule: once, enabled: true, last_run: at, done: true }),
    ];
    const { target, lines } = render(RoutinesPage, {});
    expect(lines()).toContain("Ran Dec 3, 1:32 AM");
    expect(text(target.querySelector(".when"))).toMatch(
      /^Once, Dec 3, 1:32 AM · /,
    );
    expect(target.querySelector(".switch")).toBeNull();
    expect(
      target.querySelector("[aria-label='Delete routine']"),
    ).not.toBeNull();
  });
});

/** The page with `routines`, and the form's fields. */
function form(...routines: RoutineView[]) {
  views.routines = routines;
  const page = render(RoutinesPage, {});
  const { target } = page;
  const field = <T extends HTMLElement>(label: string) =>
    target.querySelector<T>(`[id='${labelFor(target, label)}']`)!;
  const { pick: choose, ...select } = selects(() => target, flushSync);
  /** Chooses the radio labelled `label`, in "Posting to". */
  const pick = (label: string) => {
    const radios = [
      ...target.querySelectorAll<HTMLElement>("form fieldset label"),
    ];
    radios
      .find((l) => text(l) === label)!
      .querySelector("input")!
      .click();
    flushSync();
  };
  /**
   * What "Posting to" shows: the radios chosen, then the chat chosen or the
   * name typed under them, if any.
   */
  const posting = () => {
    const group = target.querySelector(".segments")?.closest("fieldset");
    const radios = group?.querySelectorAll("input:checked") ?? [];
    const words = [...radios].map((radio) => text(radio.closest("label")));
    const under = group?.querySelector(".field button, .field input");
    if (!under) return words;
    const typed = under instanceof HTMLInputElement ? under.value : null;
    return [...words, typed ?? text(under)];
  };
  const heading = () => target.querySelector("form h2")?.textContent;
  /** Turns the weekly routine's `day`, by its full name, on or off. */
  const toggle = (day: string) => {
    target.querySelector<HTMLElement>(`[aria-label='${day}']`)!.click();
    flushSync();
  };
  /** The full names of the weekly routine's days that are on. */
  const daysOn = () =>
    [...target.querySelectorAll(".days input:checked")]
      .map((box) => box.getAttribute("aria-label"))
      .sort();
  return {
    ...page,
    ...select,
    field,
    choose,
    pick,
    posting,
    heading,
    toggle,
    daysOn,
  };
}

/** The page with `routines`, editing the first, and the form's fields. */
function editing(...routines: RoutineView[]) {
  const page = form(...routines);
  /** The first card's edit button, a new one each time the card shows. */
  const editButton = () =>
    page.target.querySelector<HTMLElement>("[aria-label='Edit routine']")!;
  editButton().click();
  flushSync();
  return { ...page, editButton };
}

/** The id of the field labelled `label`. */
function labelFor(target: HTMLElement, label: string): string {
  const labels = [...target.querySelectorAll("label")];
  const found = labels.find((l) => l.textContent?.trim() === label);
  return found?.getAttribute("for") ?? "";
}

const SAME = "The same chat each time";
const EACH = "A new chat each time";
const EXISTING = "Use an existing chat";
const CREATE = "Create a new chat for this routine";

describe("the chat a routine posts to", () => {
  it("tells chats of one title apart by their last activity's day", () => {
    const at = (date: number, hour = 9) =>
      new Date(new Date().getFullYear(), 10, date, hour, 14).getTime();
    const chat = (id: string, title: string, updated_at: number) =>
      ({ id, home: "cloud", title, updated_at }) as ChatSummary;
    views.chats = [
      chat("a", "Daily summary", at(14)),
      chat("b", "Daily summary", at(13)),
      chat("c", "Notes", at(12)),
      chat("d", "Notes", at(12, 15)),
      chat("plan", "Plan", at(12)),
    ];
    const { offers, pick } = form();
    pick(SAME);
    pick(EXISTING);
    // Where the day repeats too, the time tells them apart.
    expect(offers("Chat").names).toEqual([
      "Daily summary · Nov 14",
      "Daily summary · Nov 13",
      "Notes · Nov 12, 9:14 AM",
      "Notes · Nov 12, 3:14 PM",
      "Plan",
    ]);
  });

  it("offers its home's chats alone, telling titles apart there", () => {
    views.chats = [
      { id: "a", home: "cloud", title: "Notes" },
      { id: "b", home: "laptop", title: "Notes" },
      { id: "c", home: "laptop", title: "Plan" },
      // Nor one that it doesn't save.
      { id: "d", home: "cloud", title: "Tide", incognito: true },
    ] as ChatSummary[];
    const { fill, submit, choose, offers, pick, posting } = form();
    const offered = () => offers("Chat").names;
    pick(SAME);
    pick(EXISTING);
    // Another home's chat of the same title takes no day.
    expect(offered()).toEqual(["Notes"]);
    expect(posting()).toEqual([SAME, EXISTING, "Notes"]);
    // The chat chosen was the other home's, so it goes with it.
    choose("On", "Work laptop");
    expect(posting()).toEqual([EACH]);
    pick(SAME);
    pick(EXISTING);
    expect(offered()).toEqual(["Notes", "Plan"]);
    expect(posting()).toEqual([SAME, EXISTING, "Notes"]);
    // Of the two chats of that title, the new home's.
    fill("textarea", "Water the plants");
    submit();
    expect(sent).toMatchObject([
      { home: "laptop", posts: { kind: "chat", id: "b" } },
    ]);
  });

  const note = "This routine's previous chat was deleted.";

  it("is the routine's own, which a save leaves, until another is picked", () => {
    const own = { posts: { kind: "own", name: null } } as const;
    const { field, offers, pick, posting, submit, lines } = editing(
      routine({ ...own, chat_deleted: true }),
    );
    expect(posting()).toEqual([SAME, CREATE, ""]);
    expect(lines()).toContain(note);
    const described = field("Chat name (optional)").getAttribute(
      "aria-describedby",
    );
    expect(text(document.getElementById(described!))).toBe(note);

    pick(EXISTING);
    expect(posting()).toEqual([SAME, EXISTING, "Notes"]);
    expect(offers("Chat").names).toEqual(["Notes"]);
    expect(lines()).not.toContain(note);
    submit();
    const notes = { kind: "chat", id: "notes" };
    expect(sent).toMatchObject([{ id: "r", posts: notes }]);

    // Left as it is, the save doesn't say where it posts.
    const left = editing(routine({ ...own, chat_deleted: true }));
    left.submit();
    expect(sent[1]).toMatchObject({ id: "r", posts: null });

    // One that only asks for its own chat had none deleted.
    const asks = editing(routine(own));
    expect(asks.posting()).toEqual([SAME, CREATE, ""]);
    expect(asks.lines()).not.toContain(note);
  });

  it("is the one a run made while the form is open", () => {
    const own = routine({ posts: { kind: "own", name: null } });
    const { offers, posting, submit, lines } = editing({
      ...own,
      chat_deleted: true,
    });
    expect(posting()).toEqual([SAME, CREATE, ""]);
    views.routines = [routine()];
    flushSync();
    expect(posting()).toEqual([SAME, EXISTING, "Notes"]);
    expect(offers("Chat").names).toEqual(["Notes"]);
    expect(lines()).not.toContain(note);
    submit();
    expect(sent).toMatchObject([{ id: "r", posts: null }]);
  });

  it("is the routine's again once the one picked is deleted", () => {
    const { pick, posting, submit } = editing(
      routine({ posts: { kind: "fresh" } }),
    );
    pick(SAME);
    pick(EXISTING);
    expect(posting()).toEqual([SAME, EXISTING, "Notes"]);
    views.chats = [];
    flushSync();
    expect(posting()).toEqual([EACH]);
    submit();
    expect(sent).toMatchObject([{ id: "r", posts: null }]);
  });

  it("is a new chat each time once picked", () => {
    const { pick, posting, submit } = editing(routine());
    pick(EACH);
    expect(posting()).toEqual([EACH]);
    submit();
    expect(sent).toMatchObject([{ id: "r", posts: { kind: "fresh" } }]);
  });

  it("is kept while a first sync hasn't listed it", () => {
    views.chats = [];
    const { box, pick, posting, submit, lines } = editing(routine());
    const waiting = [SAME, EXISTING, "A chat still loading"];
    expect(posting()).toEqual(waiting);
    // With no other listed either, there is none to pick.
    expect(box("Chat").disabled).toBe(true);
    expect(lines()).not.toContain(note);
    // It can still be gone back to.
    pick(CREATE);
    pick(EXISTING);
    expect(posting()).toEqual(waiting);
    submit();
    expect(sent).toMatchObject([{ id: "r", posts: null }]);
  });

  it("is named as loading, with no row of its own, beside those listed", () => {
    views.chats = [
      { id: "plan", home: "laptop", title: "Plan" },
    ] as ChatSummary[];
    const { box, offers, choose, posting, submit } = editing(routine());
    expect(posting()).toEqual([SAME, EXISTING, "A chat still loading"]);
    expect(box("Chat").disabled).toBe(false);
    expect(offers("Chat")).toMatchObject({ names: ["Plan"], checked: [] });
    choose("Chat", "Plan");
    expect(posting()).toEqual([SAME, EXISTING, "Plan"]);
    submit();
    expect(sent).toMatchObject([
      { id: "r", posts: { kind: "chat", id: "plan" } },
    ]);
  });

  it.each([
    { kind: "fresh" },
    { kind: "chat", id: "notes" },
    { kind: "own", name: null },
    { kind: "own", name: "Plants" },
  ] as const)("is left by a save after a move away and back: %o", (posts) => {
    const { pick, posting, submit } = editing(routine({ posts }));
    const before = posting();
    if (posts.kind === "fresh") {
      pick(SAME);
      pick(EACH);
    } else {
      pick(EACH);
      pick(SAME);
    }
    expect(posting()).toEqual(before);
    submit();
    expect(sent).toMatchObject([{ id: "r", posts: null }]);
  });

  it("is the one a run made, after a move away and back", () => {
    const own = routine({ posts: { kind: "own", name: null } });
    const { pick, posting, submit } = editing(own);
    pick(EACH);
    pick(SAME);
    views.routines = [routine()];
    flushSync();
    expect(posting()).toEqual([SAME, EXISTING, "Notes"]);
    submit();
    expect(sent).toMatchObject([{ id: "r", posts: null }]);
  });

  it("starts with one to create, whose name is the routine's or message's", () => {
    views.chats.push({ id: "b", home: "cloud", title: "B" } as ChatSummary);
    const { field, fill, pick, posting, submit } = form();
    fill("textarea", "Water the plants\nand the herbs");
    pick(SAME);
    expect(posting()).toEqual([SAME, CREATE, ""]);
    const name = () => field<HTMLInputElement>("Chat name (optional)");
    expect(name().placeholder).toBe("Water the plants");
    expect(name().maxLength).toBe(60);
    submit();
    const own = (name: string) => ({ posts: { kind: "own", name } });
    expect(sent[0]).toMatchObject(own("Water the plants"));

    fill("textarea", "Water the plants");
    fill(`[id='${field("Name (optional)").id}']`, "Plants");
    pick(SAME);
    expect(name().placeholder).toBe("Plants");
    submit();
    expect(sent[1]).toMatchObject(own("Plants"));

    fill("textarea", "Water the plants");
    pick(SAME);
    fill(`[id='${name().id}']`, " Garden");
    fill(`[id='${name().id}']`, " Garden ");
    submit();
    expect(sent[2]).toMatchObject(own("Garden"));
    // The next form has nothing of it.
    pick(SAME);
    expect(posting()).toEqual([SAME, CREATE, ""]);
  });

  it("to create keeps its name while others are looked at", () => {
    views.chats = [
      { id: "list", home: "cloud", title: "List" },
      { id: "plan", home: "cloud", title: "Plan" },
    ] as ChatSummary[];
    const { choose, field, fill, pick, posting } = form();
    pick(SAME);
    fill(`[id='${field("Chat name (optional)").id}']`, "Garden");
    pick(EXISTING);
    choose("Chat", "Plan");
    pick(EACH);
    pick(SAME);
    expect(posting()).toEqual([SAME, EXISTING, "Plan"]);
    pick(CREATE);
    expect(posting()).toEqual([SAME, CREATE, "Garden"]);
  });

  it("to create is saved by its name only once that changes", () => {
    const named = routine({ posts: { kind: "own", name: "Garden" } });
    const open = () => {
      const page = editing(named);
      const field = page.field<HTMLInputElement>("Chat name (optional)");
      const type = (name: string) => page.fill(`[id='${field.id}']`, name);
      return { ...page, type };
    };
    const typed = open();
    expect(typed.posting()).toEqual([SAME, CREATE, "Garden"]);
    typed.type("Herbs");
    typed.type("Garden ");
    expect(typed.posting()).toEqual([SAME, CREATE, "Garden "]);
    typed.submit();
    expect(sent[0]).toMatchObject({ posts: null });

    const renamed = open();
    renamed.type("Herbs");
    renamed.submit();
    expect(sent[1]).toMatchObject({ posts: { kind: "own", name: "Herbs" } });

    // Cleared, it gets the name that the empty field shows.
    const cleared = open();
    cleared.type("");
    const field = cleared.field<HTMLInputElement>("Chat name (optional)");
    expect(field.placeholder).toBe("Water the plants");
    cleared.submit();
    expect(sent[2]).toMatchObject({
      posts: { kind: "own", name: "Water the plants" },
    });
  });

  it("with no name is the message's to name, whatever the routine's", () => {
    const own = { kind: "own", name: null } as const;
    const { field, fill, submit } = editing(
      routine({ name: "Plants", posts: own }),
    );
    const name = field<HTMLInputElement>("Chat name (optional)");
    expect(name.placeholder).toBe("Water the plants");
    fill(`[id='${name.id}']`, "Garden");
    fill(`[id='${name.id}']`, " ");
    submit();
    expect(sent).toMatchObject([{ name: "Plants", posts: null }]);
  });

  it("is only one to create on a home with no chats", () => {
    views.chats = [];
    const { pick, posting, lines } = form();
    const first = "The routine's first run makes the chat.";
    expect(lines()).not.toContain(first);
    pick(SAME);
    expect(posting()).toEqual([SAME, ""]);
    expect(lines()).toContain(first);
  });

  it("to create stays so on another home", () => {
    views.chats.push({ id: "b", home: "cloud", title: "B" } as ChatSummary);
    const { field, fill, choose, pick, posting } = form();
    pick(SAME);
    fill(`[id='${field("Chat name (optional)").id}']`, "Garden");
    choose("On", "Work laptop");
    expect(posting()).toEqual([SAME, CREATE, "Garden"]);
  });

  it.each([
    [{ kind: "fresh" }, "a new chat each time"],
    [{ kind: "chat", id: "notes" }, "Notes"],
    [{ kind: "chat", id: "unread" }, "a chat still loading"],
    [{ kind: "own", name: null }, "a new chat just for this routine"],
    [
      { kind: "own", name: "Plants" },
      'a new chat just for this routine, "Plants"',
    ],
  ] as const)("reads in the routine's row: %o", (posts, words) => {
    views.routines = [routine({ posts, auto: false })];
    const { target } = render(RoutinesPage, {});
    expect(text(target.querySelector(".routine .when"))).toBe(
      `Weekdays at 7:30 AM · on Work laptop, in ${words}`,
    );
  });
});

describe("editing a routine", () => {
  it("loads it into the form, and saves what changed", async () => {
    const before = routine();
    const page = editing(before);
    const { box, field, fill, submit, posting, heading, editButton } = page;
    await turns();
    expect(heading()).toBe("Edit routine");
    const prompt = field<HTMLTextAreaElement>("Message to the agent");
    expect(prompt.value).toBe("Water the plants");
    expect(document.activeElement).toBe(prompt);
    expect(field<HTMLInputElement>("Name (optional)").value).toBe("");
    expect(page.shows("When")).toBe("Weekdays");
    expect(field<HTMLInputElement>("Time").value).toBe("07:30");
    expect(posting()).toEqual([SAME, EXISTING, "Notes"]);
    // A routine stays on its home.
    expect(page.shows("On")).toBe("Work laptop");
    expect(box("On").disabled).toBe(true);
    page.press("On");
    expect(page.rows()).toEqual([]);

    fill("textarea", "Water the plants and the herbs");
    submit();
    expect(sent).toEqual([
      {
        kind: "save_routine",
        id: "r",
        home: "laptop",
        schedule: before.schedule,
        prompt: "Water the plants and the herbs",
        name: null,
        posts: null,
        enabled: false,
        auto: true,
      },
    ]);
    // The form closes, focus back where the edit began.
    expect(heading()).toBeUndefined();
    expect(document.activeElement).toBe(editButton());
  });

  it("keeps a schedule in another zone that it leaves alone", () => {
    const elsewhere = { kind: "cron", expr: "0 9 * * *", tz: "Etc/GMT+12" };
    const before = routine({ schedule: elsewhere as RoutineView["schedule"] });
    const page = editing(before);
    const { fill, submit, choose, click, target } = page;
    const kept = /^As it is: Every day at 9:00\sAM \(Etc\/GMT\+12\)$/;
    expect(page.shows("When")).toMatch(kept);
    const { names, checked } = page.offers("When");
    expect(names).toEqual([
      expect.stringMatching(kept),
      "Every day",
      "Weekdays",
      "Weekly",
      "Once",
      "On a cron schedule",
    ]);
    expect(checked).toEqual([names[0]]);
    fill("textarea", "Water the plants and the herbs");
    submit();
    expect(sent[0]?.schedule).toEqual(elsewhere);

    // Given a new one, it takes it, in this zone.
    target.querySelector<HTMLElement>("[aria-label='Edit routine']")!.click();
    flushSync();
    choose("When", "Every day");
    click("Save");
    expect(sent[1]?.schedule).toEqual({
      kind: "cron",
      expr: "0 9 * * *",
      tz: LOCAL_TZ,
    });
  });

  it("keeps a one-off's exact time, so that one that ran stays run", () => {
    // Seconds and milliseconds, which the form's time doesn't show.
    const at = new Date("2026-11-14T08:00:30.123").getTime();
    const before = routine({
      schedule: { kind: "at", at },
      last_run: at + 1000,
      enabled: true,
    });
    const { field, fill, shows, submit, target } = editing(before);
    expect(shows("When")).toBe("Once");
    expect(field<HTMLInputElement>("Date").value).toBe("2026-11-14");
    expect(field<HTMLInputElement>("Time").value).toBe("08:00");
    fill("textarea", "Water the plants and the herbs");
    submit();
    expect(sent[0]).toMatchObject({
      schedule: { kind: "at", at },
      enabled: true,
    });

    // A new time makes a new one-off.
    target.querySelector<HTMLElement>("[aria-label='Edit routine']")!.click();
    flushSync();
    fill(`[id='${labelFor(target, "Time")}']`, "10:00");
    submit();
    const later = new Date("2026-11-14T10:00").getTime();
    expect(sent[1]?.schedule).toEqual({ kind: "at", at: later });
  });

  it("asks for a schedule in place of one it can't read", () => {
    const before = routine({ schedule: { kind: "unknown" } });
    const { shows, submit, choose, lines } = editing(before);
    expect(shows("When")).toBe("As it is: On a schedule this app can't show");
    submit();
    expect(sent).toEqual([]);
    expect(lines()).toContain("Say when.");
    choose("When", "Every day");
    submit();
    expect(sent[0]?.schedule).toMatchObject({
      kind: "cron",
      expr: "0 9 * * *",
    });
  });

  it("keeps a routine turned on while the form edits it on", () => {
    const before = routine();
    const { fill, submit } = editing(before);
    views.routines = [{ ...before, enabled: true }];
    flushSync();
    fill("textarea", "Water the plants and the herbs");
    submit();
    expect(sent[0]).toMatchObject({ enabled: true });
  });

  it("loads its name, and saves one changed, or none for one cleared", () => {
    const { field, fill, submit, target } = editing(
      routine({ name: "Plants" }),
    );
    const name = field<HTMLInputElement>("Name (optional)");
    expect(name.value).toBe("Plants");
    expect(name.maxLength).toBe(60);
    fill(`[id='${name.id}']`, "  Herbs ");
    submit();
    expect(sent[0]).toMatchObject({ id: "r", name: "Herbs" });

    target.querySelector<HTMLElement>("[aria-label='Edit routine']")!.click();
    flushSync();
    fill(`[id='${name.id}']`, " ");
    submit();
    expect(sent[1]).toMatchObject({ id: "r", name: null });
  });

  it("closes, unsaved, on Cancel", () => {
    const { click, heading, editButton } = editing(routine());
    click("Cancel");
    expect(sent).toEqual([]);
    expect(heading()).toBeUndefined();
    expect(document.activeElement).toBe(editButton());
  });

  it("stops once the routine is deleted", () => {
    const { heading } = editing(routine());
    views.routines = [];
    flushSync();
    // With no routines left, the form is a new one's.
    expect(heading()).toBe("New routine");
  });
});

describe("a routine edited in its card's place", () => {
  const names = ["Plants", "News", "Books"];
  const three = () =>
    names.map((name, i) => routine({ id: `${i}`, name, auto: false }));

  /** The page with three routines, and its list. */
  function listed() {
    const page = form(...three());
    const items = () => [...page.target.querySelectorAll(".list > li")];
    /** What each place of the list has: a card, by its name, or the form. */
    const places = () =>
      items().map((li) =>
        li.querySelector("form") ? "form" : text(li.querySelector(".title")),
      );
    /** The edit button of the card at `place`. */
    const pencil = (place: number) =>
      items()[place]!.querySelector<HTMLElement>(
        "[aria-label='Edit routine']",
      )!;
    const open = (place: number) => {
      pencil(place).click();
      flushSync();
    };
    return { ...page, items, places, pencil, open };
  }

  it.each([0, 1, 2])("has the form at place %i, and no card of it", (place) => {
    const { places, open, field, click, submit, pencil } = listed();
    expect(places()).toEqual(names);
    const during = names.with(place, "form");
    open(place);
    expect(places()).toEqual(during);
    const name = field<HTMLInputElement>("Name (optional)");
    expect(name.value).toBe(names[place]);
    click("Cancel");
    expect(places()).toEqual(names);
    expect(document.activeElement).toBe(pencil(place));

    open(place);
    expect(places()).toEqual(during);
    submit();
    expect(sent).toMatchObject([{ id: `${place}` }]);
    expect(places()).toEqual(names);
    expect(document.activeElement).toBe(pencil(place));
  });

  it("moves the form to another whose edit button is pressed", () => {
    const { places, open, click, pencil } = listed();
    open(0);
    open(2);
    expect(places()).toEqual(["Plants", "News", "form"]);
    click("Cancel");
    expect(document.activeElement).toBe(pencil(2));
  });

  it("keeps the form, and what was typed, as a run changes it", () => {
    const { places, open, fill, field } = listed();
    open(1);
    fill("textarea", "Tell me the news");
    views.routines = three().with(
      1,
      routine({ id: "1", name: "News", last_run: Date.now() }),
    );
    flushSync();
    expect(places()).toEqual(["Plants", "form", "Books"]);
    const prompt = field<HTMLTextAreaElement>("Message to the agent");
    expect(prompt.value).toBe("Tell me the news");
  });

  it("closes the form once it is deleted", () => {
    const { target, places, open, control } = listed();
    open(1);
    views.routines = three().toSpliced(1, 1);
    flushSync();
    expect(places()).toEqual(["Plants", "Books"]);
    expect(target.querySelector("form")).toBeNull();
    const button = control("New routine") as HTMLButtonElement;
    expect(button.disabled).toBe(false);
  });

  it("closes the form once it is gone from this list", () => {
    const routines = three();
    views.routines = routines;
    const { target, set, control } = render(Routines, { routines });
    target.querySelector<HTMLElement>("[aria-label='Edit routine']")!.click();
    flushSync();
    set({ routines: routines.slice(1) });
    const button = () => control("New routine") as HTMLButtonElement;
    expect(target.querySelector("form")).toBeNull();
    expect(button().disabled).toBe(false);
    // Back in it, its card takes no focus.
    set({ routines });
    expect(document.activeElement).toBe(document.body);
  });

  it("opens where its card was on screen, as a form above it closes", async () => {
    const { target, items, open } = listed();
    const page = target.querySelector<HTMLElement>("div.routines")!;
    // As its styles say, which a test doesn't load.
    page.style.overflowY = "auto";
    const scrollBy = vi.spyOn(page, "scrollBy");
    const focus = vi.spyOn(HTMLElement.prototype, "focus");
    // A card is 100 px tall, and the form 700.
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      function (this: Element) {
        const all = items();
        const place = all.findIndex((li) => li.contains(this));
        const above = all
          .slice(0, Math.max(place, 0))
          .map((li) => (li.querySelector("form") ? 700 : 100));
        return new DOMRect(
          0,
          above.reduce((sum, height) => sum + height, 0),
        );
      },
    );
    open(0);
    await turns();
    expect(scrollBy).not.toHaveBeenCalled();
    expect(focus.mock.lastCall).toEqual([{ preventScroll: true }]);
    // The second card stood 700 px down, and its form stands 100 px down.
    open(1);
    await turns();
    expect(scrollBy.mock.calls).toEqual([[0, -600]]);
  });

  it.each([
    ["wholly in view", 510, 0],
    ["cut off by the view's end", 511, 1],
    ["cut off by the view's top", -1, 1],
  ])("scrolls no more than its first field needs: %s", async (_, top, n) => {
    const { target, open, field } = listed();
    const page = target.querySelector<HTMLElement>("div.routines")!;
    // As its styles say, which a test doesn't load.
    page.style.overflowY = "auto";
    // The view is 600 px tall, and the field 90.
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      function (this: Element) {
        if (this === page) return new DOMRect(0, 0, 400, 600);
        const at = this instanceof HTMLTextAreaElement ? top : 0;
        return new DOMRect(0, at, 400, 90);
      },
    );
    const scrollBy = vi.spyOn(page, "scrollBy");
    const shown: unknown[] = [];
    vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (
      this: Element,
      how,
    ) {
      shown.push([this, how]);
    });
    open(1);
    await turns();
    const prompt = field("Message to the agent");
    expect(document.activeElement).toBe(prompt);
    expect(scrollBy).not.toHaveBeenCalled();
    expect(shown).toEqual(Array(n).fill([prompt, { block: "nearest" }]));
  });

  it("brings its card into view as the form closes", () => {
    const { items, open, click } = listed();
    const shown: unknown[] = [];
    vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (
      this: Element,
      how,
    ) {
      shown.push([items().indexOf(this as HTMLElement), how]);
    });
    open(1);
    expect(shown).toEqual([]);
    click("Cancel");
    expect(shown).toEqual([[1, { block: "nearest" }]]);
  });
});

describe("turning a routine on or off", () => {
  it("keeps the rest of it as it is, and leaves where it posts", () => {
    const before = routine();
    views.routines = [before];
    const { target } = render(RoutinesPage, {});
    target.querySelector<HTMLInputElement>(".switch input")!.click();
    const { id, home, schedule, prompt, name, auto } = before;
    const kept = { id, home, schedule, prompt, name, auto };
    expect(sent).toEqual([
      { kind: "save_routine", ...kept, posts: null, enabled: true },
    ]);
  });
});

describe("running a routine now", () => {
  const button = (target: HTMLElement) =>
    target.querySelector<HTMLButtonElement>('[aria-label="Run routine now"]')!;

  it("asks its home to, and can't again until its home runs it", () => {
    views.routines = [routine({ enabled: true })];
    const { target, text } = render(RoutinesPage, {});
    expect(button(target).title).toBe("Run now");
    button(target).click();
    expect(sent).toEqual([{ kind: "run_routine", id: "r" }]);

    views.routines = [routine({ enabled: true, running: true })];
    flushSync();
    expect(button(target).disabled).toBe(true);
    expect(text()).toContain("Running…");

    views.routines = [routine({ enabled: true, last_run: Date.now() })];
    flushSync();
    expect(button(target).disabled).toBe(false);
    expect(text()).not.toContain("Running…");
  });

  it("asks the same for a routine that is off", () => {
    views.routines = [routine({ enabled: false })];
    const { target } = render(RoutinesPage, {});
    expect(button(target).disabled).toBe(false);
    expect(button(target).title).toBe("Run now");
    button(target).click();
    expect(sent).toEqual([{ kind: "run_routine", id: "r" }]);
  });
});

describe("letting a routine go ahead without asking", () => {
  /** The form's checkbox for it, and the words that describe the box. */
  function goAheadBox(target: HTMLElement) {
    const box = [...target.querySelectorAll("label")]
      .find((l) => l.textContent?.trim() === "Skip approvals for this routine")!
      .querySelector("input")!;
    const hint = box.getAttribute("aria-describedby")!;
    const words = document.getElementById(hint)!.textContent;
    return { box, words: words.replace(/\s+/g, " ").trim() };
  }

  it("is off for a new routine, and saves it either way", () => {
    const { target, fill, submit } = render(RoutinesPage, {});
    const { box, words } = goAheadBox(target);
    expect(words).toBe(
      "A run always starts at its time. With this on, its actions don't " +
        "wait for your approval, but payments over your wallet budget still " +
        "do.",
    );
    expect(box.checked).toBe(false);
    fill("textarea", "Water the plants");
    submit();
    box.click();
    fill("textarea", "Feed the cat");
    submit();
    expect(sent.map(({ prompt, auto }) => [prompt, auto])).toEqual([
      ["Water the plants", false],
      ["Feed the cat", true],
    ]);
    // The next starts off again.
    expect(box.checked).toBe(false);
  });

  it.each([true, false])(
    "shows an edited routine's, %s, and saves a change",
    (auto) => {
      const { target, submit } = editing(routine({ auto }));
      const { box } = goAheadBox(target);
      expect(box.checked).toBe(auto);
      box.click();
      submit();
      expect(sent).toMatchObject([{ id: "r", auto: !auto }]);
    },
  );

  it("says so on the routine's line", () => {
    views.routines = [
      routine({ auto: true }),
      routine({ id: "s", prompt: "Feed the cat", auto: false }),
    ];
    const { target } = render(RoutinesPage, {});
    const items = [...target.querySelectorAll("li")];
    const says = items.map((li) =>
      li.textContent?.includes("Goes ahead without asking"),
    );
    expect(says).toEqual([true, false]);
  });

  it("is why Ask me first doesn't stop a routine", () => {
    const ask = { mode: "ask" } as SettingsView;
    const warning =
      'Approvals are on "Ask me first", so a routine stops at its first ' +
      "action and waits for you, unless you let it go ahead without asking.";
    views.settings = ask;
    views.routines = [routine({ enabled: true, auto: false })];
    const { lines } = render(RoutinesPage, {});
    expect(lines()).toContain(warning);
    views.routines = [routine({ enabled: true, auto: true })];
    flushSync();
    expect(lines()).not.toContain(warning);
  });
});

describe("a weekly routine", () => {
  it("is a choice for a new one, which needs a day at least", () => {
    const { target, fill, submit, choose, toggle, daysOn, lines } = form();
    fill("textarea", "Water the plants");
    choose("When", "Weekly");
    expect(target.querySelectorAll(".days input")).toHaveLength(7);
    expect(daysOn()).toEqual([]);
    submit();
    expect(sent).toEqual([]);
    expect(lines()).toContain("Pick at least one day.");

    toggle("Friday");
    toggle("Monday");
    expect(lines()).not.toContain("Pick at least one day.");
    submit();
    expect(sent[0]?.schedule).toEqual({
      kind: "cron",
      expr: "0 9 * * 1,5",
      tz: LOCAL_TZ,
    });
  });

  it("loads its days and time to edit, and saves the days changed", () => {
    const schedule = { kind: "cron", expr: "30 7 * * 4,1", tz: LOCAL_TZ };
    const { field, shows, submit, toggle, daysOn } = editing(
      routine({ schedule: schedule as RoutineView["schedule"] }),
    );
    expect(shows("When")).toBe("Weekly");
    expect(field<HTMLInputElement>("Time").value).toBe("07:30");
    expect(daysOn()).toEqual(["Monday", "Thursday"]);
    toggle("Thursday");
    toggle("Sunday");
    submit();
    expect(sent[0]?.schedule).toEqual({
      kind: "cron",
      expr: "30 7 * * 0,1",
      tz: LOCAL_TZ,
    });
  });

  it("keeps its cron as written while its schedule is left alone", () => {
    const schedule = { kind: "cron", expr: "0 10 * * 4,1", tz: LOCAL_TZ };
    const { fill, submit, target } = editing(
      routine({ schedule: schedule as RoutineView["schedule"] }),
    );
    fill("textarea", "Water the plants and the herbs");
    submit();
    expect(sent[0]?.schedule).toEqual(schedule);

    // A new time makes the form's own cron.
    target.querySelector<HTMLElement>("[aria-label='Edit routine']")!.click();
    flushSync();
    fill(`[id='${labelFor(target, "Time")}']`, "10:45");
    submit();
    expect(sent[1]?.schedule).toEqual({
      kind: "cron",
      expr: "45 10 * * 1,4",
      tz: LOCAL_TZ,
    });
  });
});

describe("a new routine", () => {
  it("opens from New routine, at its prompt, and closes on Cancel", async () => {
    const { click, control, fill, heading, field } = form(routine());
    expect(heading()).toBeUndefined();
    const prompt = () => field<HTMLTextAreaElement>("Message to the agent");

    click("New routine");
    await turns();
    expect(heading()).toBe("New routine");
    expect(document.activeElement).toBe(prompt());
    fill("textarea", "Water the plants");
    click("Cancel");
    expect(sent).toEqual([]);
    expect(heading()).toBeUndefined();
    expect(document.activeElement).toBe(control("New routine"));

    // It opens again empty.
    click("New routine");
    expect(prompt().value).toBe("");
  });

  it("opens above the list, in the place of its button", () => {
    const { target, click, control } = form(routine());
    const list = target.querySelector(".list")!;
    /** Whether `e` comes before the list. */
    const above = (e: Element) =>
      !!(list.compareDocumentPosition(e) & Node.DOCUMENT_POSITION_PRECEDING);
    expect(above(control("New routine"))).toBe(true);
    click("New routine");
    expect(() => control("New routine")).toThrow();
    expect(above(target.querySelector("form")!)).toBe(true);
    click("Cancel");
    expect(target.querySelector("form")).toBeNull();
    expect(above(control("New routine"))).toBe(true);
  });

  it("can't be started while one is edited, in the list", () => {
    const { target, control, click, heading } = editing(routine());
    expect(target.querySelector(".list form")).not.toBeNull();
    const button = () => control("New routine") as HTMLButtonElement;
    expect(button().disabled).toBe(true);
    click("Cancel");
    expect(button().disabled).toBe(false);
    click("New routine");
    expect(heading()).toBe("New routine");
  });

  it("shows at once while there are none, and closes once added", () => {
    const { fill, submit, heading, control } = form();
    expect(() => control("New routine")).toThrow();
    fill("textarea", "Water the plants");
    submit();
    expect(sent).toMatchObject([{ prompt: "Water the plants" }]);
    // Open until the routine is listed.
    expect(heading()).toBe("New routine");
    views.routines = [routine()];
    flushSync();
    expect(heading()).toBeUndefined();
    expect(document.activeElement).toBe(control("New routine"));
  });

  it("saves its name, if given", () => {
    const { target, fill, submit } = render(RoutinesPage, {});
    const name = `[id='${labelFor(target, "Name (optional)")}']`;
    fill("textarea", "Water the plants");
    fill(name, "Plants");
    submit();
    fill("textarea", "Feed the cat");
    submit();
    expect(sent.map(({ prompt, name }) => [prompt, name])).toEqual([
      ["Water the plants", "Plants"],
      ["Feed the cat", null],
    ]);
  });

  it("starts afresh once added, as a newly opened form", () => {
    const page = form();
    const { target, fill, submit, choose, pick, field, toggle, daysOn } = page;
    const fields = () => ({
      when: page.shows("When"),
      time: field<HTMLInputElement>("Time").value,
      home: page.shows("On"),
      posting: page.posting(),
    });
    const fresh = fields();
    expect(fresh).toEqual({
      when: "Every day",
      time: "09:00",
      home: "Cloud",
      posting: [EACH],
    });

    fill("textarea", "Water the plants");
    fill(`[id='${labelFor(target, "Time")}']`, "10:00");
    choose("When", "Weekly");
    toggle("Monday");
    choose("When", "On a cron schedule");
    fill(`[id='${labelFor(target, "Cron expression")}']`, "0 9 * * 1");
    choose("On", "Work laptop");
    pick(SAME);
    pick(EXISTING);
    submit();
    expect(sent[0]).toMatchObject({
      home: "laptop",
      posts: { kind: "chat", id: "notes" },
      schedule: { expr: "0 9 * * 1" },
    });

    expect(fields()).toEqual(fresh);
    const prompt = field<HTMLTextAreaElement>("Message to the agent");
    expect(prompt.value).toBe("");
    choose("When", "Weekly");
    expect(daysOn()).toEqual([]);
    choose("When", "On a cron schedule");
    expect(field<HTMLInputElement>("Cron expression").value).toBe("");
  });

  it("takes when, its home and its chat from their menus", () => {
    const { fill, submit, choose, offers, pick, shows } = form();
    views.chats = [
      { id: "notes", home: "laptop", title: "Notes" },
      { id: "plan", home: "laptop", title: "Plan" },
    ] as ChatSummary[];
    flushSync();
    fill("textarea", "Water the plants");
    expect(offers("When")).toMatchObject({
      names: ["Every day", "Weekdays", "Weekly", "Once", "On a cron schedule"],
      checked: ["Every day"],
    });
    choose("When", "Weekdays");
    expect(offers("On")).toMatchObject({
      names: ["Cloud", "Work laptop"],
      checked: ["Cloud"],
    });
    choose("On", "Work laptop");
    pick(SAME);
    pick(EXISTING);
    expect(offers("Chat")).toMatchObject({
      names: ["Notes", "Plan"],
      checked: ["Notes"],
    });
    choose("Chat", "Plan");
    expect(["When", "On", "Chat"].map(shows)).toEqual([
      "Weekdays",
      "Work laptop",
      "Plan",
    ]);
    submit();
    expect(sent).toMatchObject([
      {
        home: "laptop",
        posts: { kind: "chat", id: "plan" },
        schedule: { kind: "cron", expr: "0 9 * * 1-5", tz: LOCAL_TZ },
      },
    ]);
  });

  it("drops a picked chat with its home, and nothing else", () => {
    views.chats.push({ id: "b", home: "cloud", title: "B" } as ChatSummary);
    const { field, fill, choose, pick, posting, shows } = form();
    fill("textarea", "Water the plants");
    choose("When", "Weekdays");
    pick(SAME);
    pick(EXISTING);
    // The home it is on already changes nothing.
    choose("On", "Cloud");
    expect(posting()).toEqual([SAME, EXISTING, "B"]);
    choose("On", "Work laptop");
    expect(posting()).toEqual([EACH]);
    expect(shows("When")).toBe("Weekdays");
    const prompt = field<HTMLTextAreaElement>("Message to the agent");
    expect(prompt.value).toBe("Water the plants");
    // Nor does it come back with its home.
    choose("On", "Cloud");
    expect(posting()).toEqual([EACH]);
  });

  it("says which zone its times are in, unless it keeps another's", () => {
    const name = vi.spyOn(client, "zoneView").mockReturnValue({
      country: "US",
      name: "Pacific Time",
      place: "Pacific Time",
    });
    const zone = "Times are in Pacific Time.";
    expect(render(RoutinesPage, {}).lines()).toContain(zone);
    expect(name).toHaveBeenCalledWith(LOCAL_TZ);
    const tz = "Etc/GMT+12";
    const { lines } = editing(
      routine({ schedule: { kind: "cron", expr: "0 9 * * *", tz } }),
    );
    expect(lines()).not.toContain(zone);
  });
});

/**
 * Lays the page out, which happy-dom doesn't: its head, 50 px, and under it
 * its sections, as tall as their contents, or as their least height if that
 * is more. The contents are 900 px, and 150 more while "Posting to" has its
 * inset. The view shows 600 px of it, or what `resize` gives it. Opens a new
 * routine's form there then, or the one that edits the page's routine, and
 * returns how the page is used.
 */
function openLaidOut(edits = false) {
  const opened = form(routine());
  const HEAD = 50;
  let view = 600;
  const resized = new Map<object, () => void>();
  class FakeObserver {
    constructor(private readonly told: () => void) {}
    observe() {
      resized.set(this, this.told);
    }
    unobserve() {}
    disconnect() {
      resized.delete(this);
    }
  }
  vi.stubGlobal("ResizeObserver", FakeObserver);

  const page = () => document.querySelector<HTMLElement>("div.routines")!;
  const sections = () => page().querySelector<HTMLElement>(".sections")!;
  /** What the page is scrolled to, before a shorter page moves it. */
  let scrolled = 0;
  const pageHeight = () => {
    const own = page().querySelector(".inset") ? 1_050 : 900;
    const least = Number.parseFloat(sections().style.minHeight) || 0;
    return Math.max(HEAD + Math.max(own, least), view);
  };
  const scrollTop = () => (scrolled = Math.min(scrolled, pageHeight() - view));
  const is = (e: Element, name: string) => e.classList.contains(name);
  // As its styles say, which a test doesn't load.
  page().style.overflowY = "auto";
  const layout = {
    clientHeight: () => view,
    scrollHeight: pageHeight,
    scrollTop,
  };
  for (const [name, get] of Object.entries(layout)) {
    Object.defineProperty(page(), name, { configurable: true, get });
  }
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
    function (this: Element) {
      return new DOMRect(0, is(this, "sections") ? HEAD - scrollTop() : 0);
    },
  );

  const scrollTo = (top: number) => {
    scrolled = Math.max(top, 0);
    page().dispatchEvent(new Event("scroll"));
  };
  const resize = (height: number) => {
    view = height;
    for (const told of resized.values()) told();
  };
  /** How far the page is scrolled, and its height. */
  const at = () => [scrollTop(), pageHeight()];
  if (edits) {
    const edit = "[aria-label='Edit routine']";
    page().querySelector<HTMLElement>(edit)!.click();
    flushSync();
  } else opened.click("New routine");
  return { ...opened, at, scrollTo, resize, sections };
}

describe("the page a routine's form is on", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("doesn't shrink for a frame as a form opens, under reduced motion", () => {
    const { click, sections } = openLaidOut();
    // There each style's change is a transition, which no test lays out.
    const { flexShrink, transitionProperty } = sections().style;
    expect([flexShrink, transitionProperty]).toEqual(["0", "none"]);
    click("Cancel");
    expect(sections().style.transitionProperty).toBe("");
  });

  it("doesn't move as the form gets shorter, until it is scrolled", () => {
    const { pick, at, scrollTo } = openLaidOut();
    pick(SAME);
    scrollTo(500);
    expect(at()).toEqual([500, 1_100]);
    pick(EACH);
    expect(at()).toEqual([500, 1_100]);
    // The room scrolled out of sight is gone.
    scrollTo(420);
    expect(at()).toEqual([420, 1_020]);
    scrollTo(100);
    expect(at()).toEqual([100, 950]);
  });

  it("doesn't move as the form in a card's place gets shorter", () => {
    const { pick, at, scrollTo } = openLaidOut(true);
    scrollTo(500);
    expect(at()).toEqual([500, 1_100]);
    pick(EACH);
    expect(at()).toEqual([500, 1_100]);
  });

  it("is held for a view of another height", () => {
    const { pick, at, scrollTo, resize } = openLaidOut();
    pick(SAME);
    scrollTo(400);
    resize(700);
    pick(EACH);
    expect(at()).toEqual([400, 1_100]);
  });

  it("ends where it would once the form closes", () => {
    const { click, pick, at, scrollTo, sections } = openLaidOut();
    pick(SAME);
    scrollTo(500);
    pick(EACH);
    expect(at()).toEqual([500, 1_100]);
    click("Cancel");
    expect(at()).toEqual([350, 950]);
    expect(sections().getAttribute("style") ?? "").toBe("");
    // Nothing holds it any more.
    scrollTo(200);
    expect(sections().getAttribute("style") ?? "").toBe("");
  });
});
