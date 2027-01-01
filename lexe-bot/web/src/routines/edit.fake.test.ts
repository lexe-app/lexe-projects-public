// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";
import { startFake } from "../test/fake";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

beforeEach(() => vi.resetModules());

let unmountPage = () => {};
afterEach(() => {
  unmountPage();
  unmountPage = () => {};
});

describe("editing a routine, on the fake", () => {
  it("leaves a one-off that ran as run", { timeout: 30_000 }, async () => {
    const { views, dispatch } = await startFake("routine_missed");
    const plants = () => views.routines.find((r) => r.id === id);
    await until(() => expect(views.routines).toHaveLength(2));
    const { id } = views.routines.find((r) => r.prompt === "Water the plants")!;

    // Once the cloud home wakes, the one-off it missed while asleep runs.
    const cloud = views.homes.find((home) => home.kind === "cloud")!;
    dispatch({ kind: "wake", home: cloud.id });
    await until(() => expect(plants()?.last_run).not.toBeNull());
    const { last_run, schedule } = plants()!;
    const chats = views.chats.length;

    // The page, after the fake, so that both use the same Svelte.
    const { flushSync, mount, unmount } = await import("svelte");
    const Page = (await import("./RoutinesPage.svelte")).default;
    const target = document.body.appendChild(document.createElement("div"));
    const page = mount(Page, { target, props: {} });
    unmountPage = () => unmount(page);
    flushSync();

    const item = [...target.querySelectorAll("li")].find((li) =>
      li.textContent?.includes("Water the plants"),
    )!;
    item.querySelector<HTMLElement>("[aria-label='Edit routine']")!.click();
    flushSync();
    const prompt = target.querySelector("textarea")!;
    prompt.value = "Water the plants and the herbs";
    prompt.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    target.querySelector("form")!.requestSubmit();
    await until(() => expect(plants()?.prompt).toContain("the herbs"));

    // Given time to run again, it doesn't: its time is as it was.
    await new Promise((resolve) => setTimeout(resolve, 1_500));
    expect(plants()).toMatchObject({ schedule, last_run, missed: null });
    expect(views.chats).toHaveLength(chats);
  });
});

describe("a routine whose chat was deleted, on the fake", () => {
  // Its home writes it without the deleted chat then, so nothing says any
  // more that one was deleted.
  it("still posts in a new chat just for it once switched off", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("signed_in", "/routines");
    const { views, dispatch, target } = app;
    await until(() => expect(views.chats.length).toBeGreaterThan(0));
    const cloud = views.homes.find((home) => home.kind === "cloud")!;
    const chat = views.chats.find((chat) => chat.home === cloud.id)!;
    dispatch({
      kind: "save_routine",
      id: null,
      home: cloud.id,
      schedule: { kind: "cron", expr: "0 9 * * *", tz: "UTC" },
      prompt: "Water the plants",
      name: null,
      posts: { kind: "chat", id: chat.id },
      enabled: true,
      auto: false,
    });
    await app.shows(`on Cloud, in ${chat.title}`);
    dispatch({ kind: "delete", chat: chat.id });
    const own = "in a new chat just for this routine";
    await app.shows(own);

    const create = "Create a new chat for this routine";
    /** Opens the form, and reads where it has the routine post, and its note. */
    const form = () => {
      const edit = "[aria-label='Edit routine']";
      target.querySelector<HTMLElement>(edit)!.click();
      app.flushSync();
      const chosen = target.querySelectorAll("form fieldset input:checked");
      const words = [...chosen].map((radio) =>
        radio.closest("label")?.textContent?.trim(),
      );
      const note = target.querySelector("form [id$='-chat-hint']");
      app.click("Cancel");
      return [words.at(-1), note !== null];
    };
    expect(form()).toEqual([create, true]);

    target.querySelector<HTMLInputElement>(".switch input")!.click();
    await until(() => {
      const [routine] = views.routines;
      expect([routine.enabled, routine.pending]).toEqual([false, false]);
    });
    app.flushSync();
    expect(app.text()).toContain(own);
    expect(form()).toEqual([create, false]);
  });
});

describe("a routine with a chat to create, on the fake", () => {
  it("posts in the one its first run makes, by the name given", {
    timeout: 30_000,
  }, async () => {
    const app = await startApp("signed_in", "/routines");
    const { views, target } = app;
    await until(() => expect(views.chats.length).toBeGreaterThan(0));
    app.click("New routine");
    app.fill("form textarea", "Water the plants");
    const same = [...target.querySelectorAll("form fieldset label")].find((l) =>
      l.textContent?.includes("The same chat"),
    )!;
    same.querySelector("input")!.click();
    app.flushSync();
    app.fill("form [id$='-chat-name']", "Garden");
    app.submit();
    await app.shows('in a new chat just for this routine, "Garden"');
    const routine = () =>
      views.routines.find((r) => r.prompt === "Water the plants")!;
    await until(() => expect(routine().pending).toBe(false));

    app.dispatch({ kind: "run_routine", id: routine().id });
    await app.shows("on Cloud, in Garden");
    const made = views.chats.find(({ title }) => title === "Garden");
    expect(routine().posts).toEqual({ kind: "chat", id: made?.id });
  });
});
