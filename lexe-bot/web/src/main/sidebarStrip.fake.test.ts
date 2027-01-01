// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";
import { fillField } from "../test/box";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

type HappyDom = {
  happyDOM: { setViewport(viewport: { width: number }): void };
};
const { happyDOM } = window as unknown as HappyDom;
const originalWidth = window.innerWidth;

beforeEach(() => localStorage.clear());
afterEach(() => {
  localStorage.clear();
  happyDOM.setViewport({ width: originalWidth });
});

const named = (e: Element | null | undefined) =>
  e?.getAttribute("aria-label") ?? e?.textContent?.replace(/\s+/g, " ").trim();

/** The app as its page loads, `width` wide, once it shows the homes. */
async function start({
  scenario = "signed_in",
  width = 1280,
  path = "/",
}: {
  scenario?: FakeScenario;
  width?: number;
  path?: string;
} = {}) {
  vi.resetModules();
  happyDOM.setViewport({ width });
  const app = await startApp(scenario, path);
  const { target, flushSync, views } = app;
  await until(() => {
    flushSync();
    expect(views.homes).toHaveLength(2);
    expect(views.chats).not.toHaveLength(0);
    expect(views.credits).not.toBeNull();
    expect(target.querySelector("main")).not.toBeNull();
  });
  const strip = () => target.querySelector<HTMLElement>(".strip");
  /** The open sidebar, which stays under the strip, out of reach. */
  const open = () => target.querySelector<HTMLElement>(".side .open")!;
  const controls = () => [
    ...strip()!.querySelectorAll<HTMLElement>("a, button"),
  ];
  /** The strip's control named `name`, which the test fails without. */
  const control = (name: string) => {
    const found = controls().find((e) => named(e) === name);
    if (!found) throw new Error(`No ${name} in ${controls().map(named)}`);
    return found;
  };
  /** What a control's mark says, to a screen reader. */
  const says = (name: string) => {
    const id = control(name).getAttribute("aria-describedby");
    return id && document.getElementById(id)?.textContent;
  };
  const focused = (within: HTMLElement | null, name: string) =>
    until(() => {
      flushSync();
      expect(within?.contains(document.activeElement)).toBe(true);
      expect(named(document.activeElement)).toContain(name);
    });
  /** Collapses the sidebar by its button, and waits for the focus to move. */
  const collapse = async () => {
    open().querySelector<HTMLElement>(".sidebar-toggle")!.click();
    flushSync();
    await focused(strip(), "Expand sidebar");
  };
  return { ...app, strip, open, controls, control, says, focused, collapse };
}

describe("the collapsed sidebar, on the fake", () => {
  it("has the buttons used most, and marks the page that shows", {
    timeout: 60_000,
  }, async () => {
    const { controls, control, says, collapse, flushSync } = await start();
    await collapse();
    expect(controls().map(named)).toEqual([
      "Expand sidebar",
      "New chat",
      "Search chats",
      "Routines",
      "Files",
      "Cloud",
      "Work laptop",
      "Credits",
      "Account",
    ]);
    const current = () =>
      controls()
        .filter((e) => e.getAttribute("aria-current") === "page")
        .map(named);
    expect(current()).toEqual(["New chat"]);
    for (const page of ["Routines", "Files", "Credits", "New chat"]) {
      control(page).click();
      flushSync();
      expect(current()).toEqual([page]);
    }

    expect(says("Expand sidebar")).toBeNull();
    expect(says("Cloud")).toBe("Asleep");
    expect(says("Work laptop")).toBe("Not paired");
  });

  it("says by the expand button that a chat waits for the user", {
    timeout: 60_000,
  }, async () => {
    const { says, collapse } = await start({ scenario: "sandbox_off_waiting" });
    await collapse();
    await until(() => expect(says("Expand sidebar")).toBe("Waiting for you"));
  });

  it("moves the focus to what each button stands for", {
    timeout: 60_000,
  }, async () => {
    const { strip, open, control, collapse, focused } = await start();
    await collapse();
    control("Expand sidebar").click();
    await focused(open(), "Collapse sidebar");
    expect(strip()).toBeNull();

    await collapse();
    control("Search chats").click();
    await focused(open(), "Search chats");
    expect(document.activeElement?.tagName).toBe("INPUT");

    await collapse();
    control("Work laptop").click();
    await focused(open(), "Work laptop");
    expect(document.activeElement?.className).toContain("home-row");
  });

  it("is as it was left once the page loads again", {
    timeout: 120_000,
  }, async () => {
    const first = await start();
    expect(first.strip()).toBeNull();
    await first.collapse();
    first.unload();

    const second = await start();
    expect(second.strip()).not.toBeNull();
    second.control("Expand sidebar").click();
    await second.focused(second.open(), "Collapse sidebar");
    second.unload();

    expect((await start()).strip()).toBeNull();
  });

  it("leaves the open sidebar as it was, out of reach meanwhile", {
    timeout: 60_000,
  }, async () => {
    const { open, control, collapse, focused, flushSync, views } =
      await start();
    const list = open().querySelector<HTMLElement>(".chats")!;
    list.scrollTop = 40;
    [...open().querySelectorAll<HTMLElement>("button")]
      .find((e) => named(e) === "Pair this device")!
      .click();
    flushSync();
    fillField(open().querySelector(".pair input")!, "1234");
    expect(open().inert).toBe(false);

    await collapse();
    expect(open().inert).toBe(true);
    control("Expand sidebar").click();
    await focused(open(), "Collapse sidebar");
    expect(open().inert).toBe(false);
    expect(open().querySelector(".chats")).toBe(list);
    expect(list.scrollTop).toBe(40);
    const code = open().querySelector<HTMLInputElement>(".pair input");
    expect(code?.value).toBe("1234");

    // The chats found stay in the list's place.
    const box = open().querySelector<HTMLInputElement>("input[type=search]")!;
    fillField(box, "lisbon");
    const found = () => open().querySelector(".hit .title")?.textContent;
    await until(() => {
      flushSync();
      expect(views.search).toMatchObject({ kind: "hits", query: "lisbon" });
      expect(found()).toBe("Three days in Lisbon");
    });
    await collapse();
    control("Search chats").click();
    await focused(open(), "Search chats");
    expect(box.value).toBe("lisbon");
    expect(found()).toBe("Three days in Lisbon");
  });

  it("gives way to the drawer in a narrow window, whatever is stored", {
    timeout: 120_000,
  }, async () => {
    localStorage.setItem("lexe-bot:sidebar", "collapsed");
    const { strip, target, flushSync, unload } = await start({ width: 879 });
    expect(strip()).toBeNull();
    expect(target.querySelector(".side")).toBeNull();
    target
      .querySelector<HTMLElement>("button[aria-label='Chats and homes']")!
      .click();
    flushSync();
    const drawer = target.querySelector<HTMLElement>(".drawer")!;
    expect(strip()).toBeNull();
    expect(drawer.querySelector<HTMLElement>(".open")?.inert).toBe(false);
    expect(drawer.querySelector(".sidebar-toggle")).toBeNull();
    expect(drawer.querySelector(".chats")).not.toBeNull();

    // The narrowest window wide enough for the strip.
    unload();
    expect((await start({ width: 880 })).strip()).not.toBeNull();
  });
});
