// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });

let unmountPage = () => {};
afterEach(() => {
  unmountPage();
  document.body.replaceChildren();
});

describe("editing a routine, on the fake", () => {
  it("leaves a one-off that ran as run", { timeout: 30_000 }, async () => {
    vi.resetModules();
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
