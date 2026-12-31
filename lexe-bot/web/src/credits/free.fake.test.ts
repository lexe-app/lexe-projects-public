// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { chatPath } from "../lib/router.svelte";
import { startApp, until } from "../test/app";
import { sizeMessageList } from "../test/list";
import { refillWhen } from "./simple";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

sizeMessageList();

const LIMIT = "Out of credits. More <time>.";
const DOOR = "Add an email address to get 100 free credits each day.";
const GOES_ON =
  "Your cloud computer is out of credits. Chat can continue without it.";

/** The app on the fake in `scenario`, at `path`, once its credit is read. */
async function start(scenario: FakeScenario, path = "/") {
  vi.resetModules();
  const app = await startApp(scenario, path);
  await until(() => expect(app.views.credits).not.toBeNull());
  app.flushSync();
  const line = () => app.target.querySelector(".nav.credits");
  const composer = () => app.target.querySelector(".foot textarea");
  /** The free tier's limit: in a new chat's welcome, or an open chat's foot. */
  const limit = () => app.target.querySelector(".out");
  const foot = () => app.target.querySelector(".foot.out");
  /** `words`, with `<time>` as the device writes the day's reset. */
  const at = (words: string) => {
    const reset = app.views.credits?.summary?.refill?.at;
    return words.replace("<time>", reset ? refillWhen(reset) : "");
  };
  return { ...app, line, composer, limit, foot, at };
}

/** `app`'s chat `id`, opened from the sidebar. */
async function open(app: Awaited<ReturnType<typeof start>>, id: string) {
  const path = chatPath(id);
  app.target.querySelector<HTMLElement>(`a[href="${path}"]`)?.click();
  await until(() => expect(location.pathname).toBe(path));
  app.flushSync();
}

/** The app on the fake in `scenario`, at its chat "Three days in Lisbon". */
async function openChat(scenario: FakeScenario) {
  const app = await start(scenario);
  const lisbon = () =>
    app.views.chats.find((chat) => chat.title === "Three days in Lisbon");
  await until(() => expect(lisbon()).toBeDefined());
  await open(app, lisbon()!.id);
  /** The labels of the actions under its messages and replies. */
  const actions = () => {
    app.flushSync();
    const buttons = app.target.querySelectorAll(".chat-page .actions button");
    return [...buttons].map((button) => button.getAttribute("aria-label"));
  };
  return { ...app, actions };
}

describe("the free tier on the fake", () => {
  it("links to Credits without a balance in Chats", async () => {
    for (const scenario of [
      "free_day_left",
      "free_day_spent",
      "free_door",
      "free_trial",
      "free_computer_spent",
    ] as const) {
      const { line, unload } = await start(scenario);
      await until(() => expect(line()?.textContent?.trim()).toBe("Credits"));
      expect(line()?.getAttribute("href")).toBe("/credits");
      unload();
    }
  });

  it("marks the low amount beside the composer", {
    timeout: 30_000,
  }, async () => {
    const { target, at } = await start("free_day_low");
    const status = () =>
      target.querySelector(".chat-page .foot a[href='/credits']");
    await until(() =>
      expect(status()?.getAttribute("aria-label")).toBe(
        at("Only 8 credits left, back to 100 <time>."),
      ),
    );
    expect(status()?.querySelector("strong.low")?.textContent).toBe(
      "Only 8 credits left",
    );
  });

  it("chats while the day lasts", { timeout: 30_000 }, async () => {
    const { composer, limit, shows } = await start("free_day_left");
    await shows("What should we do?");
    await until(() => expect(composer()).not.toBeNull());
    expect(limit()).toBeNull();
  });

  it("says the limit in a new chat's welcome", {
    timeout: 30_000,
  }, async () => {
    const { composer, limit, foot, at, target, flushSync } =
      await start("free_day_spent");
    await until(() => expect(limit()).not.toBeNull());
    const words = limit()?.textContent?.replace(/\s+/g, " ").trim();
    expect(words).toBe(`${at(LIMIT)} See plan`);
    expect(limit()?.classList.contains("welcome")).toBe(true);
    expect(limit()?.querySelector("p")?.getAttribute("role")).toBe("status");
    expect(composer()).toBeNull();
    expect(foot()).toBeNull();
    expect(target.querySelector(".welcome h2")).toBeNull();

    // The notice leads to the plan offer.
    limit()?.querySelector<HTMLElement>("a")?.click();
    flushSync();
    expect(location.pathname).toBe("/credits");
    await until(() =>
      expect(target.querySelector("section.plan")?.textContent).toContain(
        "Start the plan",
      ),
    );
  });

  it("says the limit in an open chat's box", { timeout: 30_000 }, async () => {
    const app = await openChat("free_day_spent");
    await until(() => expect(app.foot()).not.toBeNull());
    expect(app.foot()?.textContent).toContain(app.at(LIMIT));
    expect(app.composer()).toBeNull();
  });

  it("hides Edit, Rewind and Regenerate while the day is spent", {
    timeout: 30_000,
  }, async () => {
    for (const [scenario, sends] of [
      ["free_day_left", true],
      ["free_day_spent", false],
    ] as const) {
      const app = await openChat(scenario);
      await until(() => expect(app.actions()).toContain("Copy reply"));
      expect(app.actions().includes("Regenerate reply")).toBe(sends);
      expect(app.actions().includes("Edit message")).toBe(sends);
      expect(app.actions().includes("More for this message")).toBe(sends);
      expect(app.actions()).toContain("More for this reply");
      app.unload();
    }
  });

  it("leaves nothing under the limit that would send", {
    timeout: 60_000,
  }, async () => {
    /** Sends `text` in a new chat, and waits for its turn to end: its id. */
    async function turn(app: Awaited<ReturnType<typeof start>>, text: string) {
      const before = new Set(app.views.chats.map((chat) => chat.id));
      app.dispatch({ kind: "send", chat: null, text, model: null });
      const made = () => app.views.chats.find((chat) => !before.has(chat.id));
      await until(() => expect(made()?.held && made()?.run).toBe("idle"));
      return made()!.id;
    }
    const buttons = (app: Awaited<ReturnType<typeof start>>) => {
      app.flushSync();
      const all = app.target.querySelectorAll<HTMLButtonElement>(
        ".chat-page .body button",
      );
      return [...all];
    };
    const named = (app: Awaited<ReturnType<typeof start>>, name: string) =>
      buttons(app).filter((button) => button.textContent?.trim() === name);

    // Two turns spend the 62 credits left of the day: a question, and a
    // turn stopped at its bound, each in a chat of its own.
    const app = await start("free_day_left");
    const asked = await turn(app, "Help me choose a size");
    const looped = await turn(app, "Run the loop");
    await open(app, asked);
    await until(() => expect(app.foot()).not.toBeNull());
    for (const size of ["Small", "Medium", "Large"]) {
      expect(named(app, size).map((answer) => answer.disabled)).toEqual([true]);
    }
    await open(app, looped);
    await until(() => expect(named(app, "Continue")).toHaveLength(1));
    expect(named(app, "Continue")[0].disabled).toBe(true);
    app.unload();

    // A failed turn, and another.
    const again = await start("free_day_left");
    const failed = await turn(again, "This will fail");
    await turn(again, "A quick one");
    await open(again, failed);
    await until(() => expect(again.foot()).not.toBeNull());
    await again.shows("The model's provider stopped answering.");
    expect(named(again, "Try again")).toEqual([]);
  });

  it("says why the day waits, and opens Settings for an email", {
    timeout: 30_000,
  }, async () => {
    const { limit, target, flushSync } = await start("free_door");
    await until(() => expect(limit()?.textContent).toContain(DOOR));
    const controls = [...(limit()?.querySelectorAll(".credit-limit a") ?? [])];
    expect(controls.map((control) => control.textContent?.trim())).toEqual([
      "Add email",
    ]);
    (controls[0] as HTMLElement).click();
    flushSync();
    expect(location.pathname).toBe("/settings/account");
    const add = () => target.querySelector('[aria-label="Add email"]');
    await until(() => expect(document.activeElement).toBe(add()));
  });

  it("says Cloud goes on without its computer, by the box", {
    timeout: 30_000,
  }, async () => {
    const app = await start("free_computer_spent");
    await app.shows(GOES_ON);
    await until(() => expect(app.composer()).not.toBeNull());
    expect(app.limit()).toBeNull();

    // A chat on Cloud says so above its box.
    app.dispatch({ kind: "send", chat: null, text: "Hi", model: null });
    const spent = () => app.target.querySelector(".foot .spent");
    await until(() => expect(spent()?.textContent).toContain(GOES_ON));
    expect(app.composer()).not.toBeNull();
  });

  it("leads the Credits page with the day", { timeout: 30_000 }, async () => {
    const { shows, at, text, target } = await start("free_trial", "/credits");
    await shows(
      at("62 of 100 free credits left today. They go back to 100 at <time>."),
    );
    // What the balance pays for, under its amount.
    await shows("Your cloud computer runs on them.");
    const extra = target.querySelector(".extra");
    expect(extra?.querySelector(".value")?.textContent?.trim()).toBe(
      "2,400 credits",
    );
    expect(extra?.querySelector(".about")?.textContent).toBe(
      "Your cloud computer runs on them.",
    );
    expect(text()).not.toContain("You have 2,400 credits");
  });

  it("runs the cheapest model, the others a plan's", async () => {
    const { target, flushSync, views } = await start("free_day_left");
    const picker = () =>
      target.querySelector<HTMLElement>('.foot [aria-label^="Model: "]');
    await until(() => expect(picker()).not.toBeNull());
    expect(picker()?.getAttribute("aria-label")).toBe(
      "Model: DeepSeek V4.1 Flash 1214",
    );
    picker()?.click();
    flushSync();
    const rows = [
      ...target.querySelectorAll<HTMLButtonElement>("[role=menuitemradio]"),
    ];
    const shown = rows.map((row) => [
      row.textContent?.replace(/\s+/g, " ").trim(),
      row.disabled,
    ]);
    const tee = "(who can read it: only you)";
    expect(shown).toEqual([
      [`DeepSeek V4.1 Flash 1214 ${tee}`, false],
      [`GLM 5.3 ${tee} With a plan`, true],
      [`Kimi K3.1 Pro ${tee} With a plan`, true],
    ]);

    // A pick applies to this chat alone, leaving the plan preference intact.
    expect(views.settings?.model).toBeNull();
    rows[0].click();
    flushSync();
    expect(views.settings?.model).toBeNull();
  });

  it("says when routines on Cloud run", { timeout: 30_000 }, async () => {
    const { shows } = await start("free_day_left", "/routines");
    await shows(
      "With a plan, routines on Cloud run at their set times. Without one, a " +
        "routine on Cloud runs when Cloud is next awake.",
    );
  });
});

describe("a plan account on the fake", () => {
  it("reads as before Free", { timeout: 30_000 }, async () => {
    const app = await start("signed_in");
    await until(() => expect(app.line()?.textContent?.trim()).toBe("Credits"));
    expect(app.line()?.classList.contains("negative")).toBe(false);
    await app.shows("What should we do?");
    await until(() => expect(app.composer()).not.toBeNull());
    expect(app.limit()).toBeNull();
    expect(app.text()).not.toContain("free credits");
    await until(() => expect(app.views.models.length).toBeGreaterThan(0));
    expect(app.views.models.some((model) => model.with_plan)).toBe(false);
    app.unload();

    const page = await start("signed_in", "/credits");
    await page.shows("You have 15,345 credits");
    expect(page.text()).not.toContain("free credits");
  });
});
