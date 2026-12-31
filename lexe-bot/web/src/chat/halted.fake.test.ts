// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Route } from "../lib/router.svelte";
import { BOX } from "../test/box";
import { startFake } from "../test/fake";
import { sizeMessageList } from "../test/list";

// The confirmation, as the user agrees to it.
const confirmDialog = vi.hoisted(() =>
  vi.fn(
    async (_: { title: string; body?: string; confirmLabel: string }) => true,
  ),
);
vi.mock("../ui/confirm", () => ({ confirmDialog }));

const until = (check: () => void, timeout = 10_000) =>
  vi.waitFor(check, { timeout, interval: 5 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

const TITLE = "Cloud stopped to keep your chats safe";
const BODY =
  /^lexe\.bot's server sent an older copy of your chats than the copy it sent before\./;

sizeMessageList();

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
});

/** The app on the fake's `home_halted`, at `route`, given "Packing"'s id. */
async function start(route: (packing: string) => Route) {
  vi.resetModules();
  const { views, dispatch } = await startFake("home_halted");
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("../main/Main.svelte")).default;
  const packing = () => views.chats.find((chat) => chat.title === "Packing");
  await until(() => expect(packing()).toBeDefined());
  await until(() => expect(views.credits).not.toBeNull());
  const shown = route(packing()!.id);
  if (shown.page === "settings") {
    const { navigate } = await import("../lib/router.svelte");
    const { detailPath } = await import("../settings/places");
    await until(() => expect(views.settings?.overview).toBeTruthy());
    const cloud = views.homes.find((home) => home.kind === "cloud")!;
    navigate(detailPath(`home/${cloud.id}`));
  }
  if (shown.page === "chat") {
    dispatch({ kind: "open_chat", chat: shown.chat });
    await until(() => expect(views.chat?.id ?? null).toBe(shown.chat));
  }
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");

  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(Main, {
    target,
    props: { route: shown, account: session.account },
  });
  unmountApp = () => unmount(app);
  flushSync();

  const page = () => target.querySelector(".chat-page")!;
  const control = (name: string, within: Element = target) =>
    [...within.querySelectorAll<HTMLElement>("button, a")].find(
      (e) => words(e) === name,
    );
  /** A home's row in the sidebar, pill, notice and all. */
  const home = (name: string) =>
    [...target.querySelectorAll(".sidebar .home")].find(
      (row) => words(row.querySelector(".home-name")) === name,
    )!;
  return { views, target, page, control, home, packing };
}

describe("a halted home, on the fake", () => {
  it("stands its notice in its chat's composer place, and starts over", {
    timeout: 30_000,
  }, async () => {
    const { views, page, control, home, packing } = await start((chat) => ({
      page: "chat",
      chat,
    }));

    // The sidebar: its title in a failed home's tone, why, and no wake.
    const cloud = home("Cloud");
    expect(words(cloud.querySelector(".pill.bad"))).toBe(TITLE);
    expect(words(cloud.querySelector(".halt p"))).toMatch(BODY);
    expect(control("Restart Cloud", cloud)).toBeDefined();
    expect(control("Wake now", cloud)).toBeUndefined();
    // The chat waits for the user, as one at an approval does.
    const marker = document.querySelector("[data-chat] .marker");
    expect(marker?.classList.contains("you")).toBe(true);

    // The chat: its run is the halt's title, with no spinner, and the
    // notice stands where the composer would.
    expect(words(page().querySelector("h1"))).toBe("Packing");
    await until(() => expect(words(page().querySelector(".run"))).toBe(TITLE));
    expect(page().querySelector(".run .spinner")).toBeNull();
    // The send it holds isn't under way.
    const held = page().querySelector(".pending");
    expect(words(held)).toBe("And a quick one for shoes?");
    expect(page().querySelector(BOX)).toBeNull();
    const foot = page().querySelector(".foot")!;
    expect(words(foot.querySelector("p"))).toMatch(BODY);

    // Confirmed, the home starts over. It shows connecting, with the notice
    // gone, then online, and the send it held runs. Focus goes from the
    // notice to the box.
    const restart = control("Restart Cloud", foot)!;
    restart.focus();
    restart.click();
    expect(confirmDialog).toHaveBeenCalledWith({
      title: TITLE,
      body:
        "Restart Cloud with the server's copy of your chats? If you don't " +
        "know why the server's copy changed, contact Lexe first.",
      confirmLabel: "Restart Cloud",
    });
    const pill = () => words(home("Cloud").querySelector(".pill"));
    await until(() => expect(pill()).toBe("Connecting"));
    expect(document.querySelector(".halt")).toBeNull();
    expect(words(page().querySelector(".run"))).not.toBe(TITLE);
    await until(() => expect(pill()).toBe("Online"));
    await until(() => expect(packing()?.run).toBe("idle"));
    expect(document.activeElement).toBe(page().querySelector(BOX));
    expect(control("Restart Cloud")).toBeUndefined();
    expect(views.homes.map((h) => h.state.kind)).not.toContain("halted");
  });

  it("is a new chat's notice, until another home is chosen", {
    timeout: 30_000,
  }, async () => {
    const { page, control, home } = await start(() => ({
      page: "chat",
      chat: null,
    }));
    expect(words(page().querySelector("h2"))).toBe(TITLE);
    expect(words(page().querySelector(".welcome p"))).toMatch(BODY);
    expect(control("Restart Cloud", page())).toBeDefined();
    // Nothing takes a message that the home would refuse.
    expect(page().querySelector(BOX)).toBeNull();
    expect(page().querySelector(".suggestions")).toBeNull();

    home("Work laptop").querySelector<HTMLElement>(".home-row")?.click();
    await until(() => expect(page().querySelector(BOX)).not.toBeNull());
    expect(words(page().querySelector("h2"))).toBe("What should we do?");
  });

  it("shows its notice in Settings, by the home", {
    timeout: 30_000,
  }, async () => {
    const { target, control } = await start(() => ({
      page: "settings",
      section: "homes",
    }));
    const row = [...target.querySelectorAll("main .home")].find(
      (row) => words(row.querySelector("h3")) === "Cloud",
    )!;
    expect(words(row.querySelector(".pill.bad"))).toBe(TITLE);
    expect(words(row.querySelector(".halt p"))).toMatch(BODY);
    expect(control("Restart Cloud", row)).toBeDefined();
  });
});
