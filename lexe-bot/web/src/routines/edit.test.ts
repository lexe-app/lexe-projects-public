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
import { turns } from "../test/turns";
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
  /** Chooses `value` in the select labelled `label`. */
  const choose = (label: string, value: string) => {
    const select = field<HTMLSelectElement>(label);
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
    flushSync();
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
  return { ...page, field, choose, heading, toggle, daysOn };
}

/** The page with `routines`, editing the first, and the form's fields. */
function editing(...routines: RoutineView[]) {
  const page = form(...routines);
  const editButton = page.target.querySelector<HTMLElement>(
    "[aria-label='Edit routine']",
  )!;
  editButton.click();
  flushSync();
  return { ...page, editButton };
}

/** The words of each of `select`'s options. */
function labels(select: HTMLSelectElement): (string | undefined)[] {
  return [...select.options].map(text);
}

/** The id of the field labelled `label`. */
function labelFor(target: HTMLElement, label: string): string {
  const labels = [...target.querySelectorAll("label")];
  const found = labels.find((l) => l.textContent?.trim() === label);
  return found?.getAttribute("for") ?? "";
}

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
    const { field } = form();
    // Where the day repeats too, the time tells them apart.
    expect(labels(field<HTMLSelectElement>("Posting to"))).toEqual([
      "A new chat each time",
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
    const { field, choose } = form();
    const posting = () => field<HTMLSelectElement>("Posting to");
    // Another home's chat of the same title takes no day.
    expect(labels(posting())).toEqual(["A new chat each time", "Notes"]);
    choose("Posting to", "a");
    // The chat chosen was the other home's, so it goes with it.
    choose("On", "laptop");
    expect(labels(posting())).toEqual([
      "A new chat each time",
      "Notes",
      "Plan",
    ]);
    expect(posting().value).toBe("fresh");
  });

  const note =
    "The routine's chat was deleted, so its next run makes a new one.";

  it("is the routine's own, which a save leaves, and can't be chosen again", () => {
    const own = { posts: { kind: "own", name: null } } as const;
    const { field, choose, submit } = editing(
      routine({ ...own, chat_deleted: true }),
    );
    const posting = field<HTMLSelectElement>("Posting to");
    const hint = () => posting.parentElement?.querySelector(".hint");
    const [option] = posting.selectedOptions;
    expect([posting.value, text(option), option?.disabled]).toEqual([
      "own",
      "A new chat just for this routine",
      true,
    ]);
    expect(text(hint())).toBe(note);
    expect(posting.getAttribute("aria-describedby")).toBe(hint()?.id);

    choose("Posting to", "notes");
    expect(labels(posting)).toEqual(["A new chat each time", "Notes"]);
    expect(hint()).toBeNull();
    submit();
    const notes = { kind: "chat", id: "notes" };
    expect(sent).toMatchObject([{ id: "r", posts: notes }]);

    // Left as it is, the save doesn't say where it posts.
    const left = editing(routine({ ...own, chat_deleted: true }));
    left.submit();
    expect(sent[1]).toMatchObject({ id: "r", posts: null });

    // One that only asks for its own chat had none deleted.
    const asks = editing(routine(own)).field("Posting to");
    expect(asks.parentElement?.querySelector(".hint")).toBeNull();
  });

  it("is the one a run made while the form is open", () => {
    const own = routine({ posts: { kind: "own", name: null } });
    const { field, submit } = editing({ ...own, chat_deleted: true });
    const posting = field<HTMLSelectElement>("Posting to");
    expect(posting.value).toBe("own");
    views.routines = [routine()];
    flushSync();
    expect(labels(posting)).toEqual(["A new chat each time", "Notes"]);
    expect(posting.value).toBe("notes");
    expect(posting.parentElement?.querySelector(".hint")).toBeNull();
    submit();
    expect(sent).toMatchObject([{ id: "r", posts: null }]);
  });

  it("is the routine's again once the one picked is deleted", () => {
    const { field, choose, submit } = editing(
      routine({ posts: { kind: "fresh" } }),
    );
    choose("Posting to", "notes");
    views.chats = [];
    flushSync();
    expect(field<HTMLSelectElement>("Posting to").value).toBe("fresh");
    submit();
    expect(sent).toMatchObject([{ id: "r", posts: null }]);
  });

  it("is a new chat each time once picked", () => {
    const { choose, submit } = editing(routine());
    choose("Posting to", "fresh");
    submit();
    expect(sent).toMatchObject([{ id: "r", posts: { kind: "fresh" } }]);
  });

  it("is kept while a first sync hasn't listed it", () => {
    views.chats = [];
    const { field, submit } = editing(routine());
    const posting = field<HTMLSelectElement>("Posting to");
    const [option] = posting.selectedOptions;
    expect([posting.value, text(option), option?.disabled]).toEqual([
      "notes",
      "A chat still loading",
      true,
    ]);
    expect(posting.parentElement?.querySelector(".hint")).toBeNull();
    submit();
    expect(sent).toMatchObject([{ id: "r", posts: null }]);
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
    const { field, fill, submit, heading, editButton } = editing(before);
    await turns();
    expect(heading()).toBe("Edit routine");
    const prompt = field<HTMLTextAreaElement>("Message to the agent");
    expect(prompt.value).toBe("Water the plants");
    expect(document.activeElement).toBe(prompt);
    expect(field<HTMLInputElement>("Name (optional)").value).toBe("");
    expect(field<HTMLSelectElement>("When").value).toBe("weekdays");
    expect(field<HTMLInputElement>("Time").value).toBe("07:30");
    expect(field<HTMLSelectElement>("Posting to").value).toBe("notes");
    // A routine stays on its home.
    const home = field<HTMLSelectElement>("On");
    expect([home.value, home.disabled]).toEqual(["laptop", true]);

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
    expect(document.activeElement).toBe(editButton);
  });

  it("keeps a schedule in another zone that it leaves alone", () => {
    const elsewhere = { kind: "cron", expr: "0 9 * * *", tz: "Etc/GMT+12" };
    const before = routine({ schedule: elsewhere as RoutineView["schedule"] });
    const { field, fill, submit, choose, click, target } = editing(before);
    const when = field<HTMLSelectElement>("When");
    expect(when.value).toBe("kept");
    expect(when.selectedOptions[0].textContent?.trim()).toMatch(
      /^As it is: Every day at 9:00\sAM \(Etc\/GMT\+12\)$/,
    );
    fill("textarea", "Water the plants and the herbs");
    submit();
    expect(sent[0]?.schedule).toEqual(elsewhere);

    // Given a new one, it takes it, in this zone.
    target.querySelector<HTMLElement>("[aria-label='Edit routine']")!.click();
    flushSync();
    choose("When", "daily");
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
    const { field, fill, submit, target } = editing(before);
    expect(field<HTMLSelectElement>("When").value).toBe("once");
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
    const { field, submit, choose, lines } = editing(before);
    expect(
      field<HTMLSelectElement>("When").selectedOptions[0].textContent?.trim(),
    ).toBe("As it is: On a schedule this app can't show");
    submit();
    expect(sent).toEqual([]);
    expect(lines()).toContain("Say when.");
    choose("When", "daily");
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
    expect(document.activeElement).toBe(editButton);
  });

  it("stops once the routine is deleted", () => {
    const { heading } = editing(routine());
    views.routines = [];
    flushSync();
    // With no routines left, the form is a new one's.
    expect(heading()).toBe("New routine");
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
    choose("When", "weekly");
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
    const { field, submit, toggle, daysOn } = editing(
      routine({ schedule: schedule as RoutineView["schedule"] }),
    );
    expect(field<HTMLSelectElement>("When").value).toBe("weekly");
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

  it("shows at once while there are none, and closes once added", () => {
    const { fill, submit, heading, control } = form();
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
    const { target, fill, submit, choose, field, toggle, daysOn } = form();
    const fields = () => ({
      when: field<HTMLSelectElement>("When").value,
      time: field<HTMLInputElement>("Time").value,
      home: field<HTMLSelectElement>("On").value,
      chat: field<HTMLSelectElement>("Posting to").value,
    });
    const fresh = fields();
    expect(fresh).toEqual({
      when: "daily",
      time: "09:00",
      home: "cloud",
      chat: "fresh",
    });

    fill("textarea", "Water the plants");
    fill(`[id='${labelFor(target, "Time")}']`, "10:00");
    choose("When", "weekly");
    toggle("Monday");
    choose("When", "cron");
    fill(`[id='${labelFor(target, "Cron expression")}']`, "0 9 * * 1");
    choose("On", "laptop");
    choose("Posting to", "notes");
    submit();
    expect(sent[0]).toMatchObject({
      home: "laptop",
      posts: { kind: "chat", id: "notes" },
      schedule: { expr: "0 9 * * 1" },
    });

    expect(fields()).toEqual(fresh);
    const prompt = field<HTMLTextAreaElement>("Message to the agent");
    expect(prompt.value).toBe("");
    choose("When", "weekly");
    expect(daysOn()).toEqual([]);
    choose("When", "cron");
    expect(field<HTMLInputElement>("Cron expression").value).toBe("");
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
