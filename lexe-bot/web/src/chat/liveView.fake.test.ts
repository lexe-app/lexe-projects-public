// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import { sizeMessageList } from "../test/list";

const until = (check: () => void, timeout = 20_000) =>
  vi.waitFor(check, { timeout, interval: 10 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

sizeMessageList();

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
});

/** The app on the fake's `scenario`, in the chat the agent handed over in. */
async function start(scenario: FakeScenario) {
  vi.resetModules();
  const { views, dispatch } = await startFake(scenario);
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Main = (await import("../main/Main.svelte")).default;
  const shop = () =>
    views.chats.find((chat) => chat.title === "A mug from the shop");
  await until(() => expect(shop()).toBeDefined());
  await until(() => expect(views.credits).not.toBeNull());
  const chat = shop()!.id;
  dispatch({ kind: "open_chat", chat });
  await until(() => expect(views.chat?.id ?? null).toBe(chat));
  const session = views.session;
  if (session?.kind !== "ready") throw new Error("Not signed in");

  const target = document.body.appendChild(document.createElement("div"));
  const route = { page: "chat", chat } as const;
  const app = mount(Main, {
    target,
    props: { route, account: session.account },
  });
  unmountApp = () => unmount(app);
  flushSync();

  const control = (name: string, within: Element = document.body) => {
    const all = within.querySelectorAll<HTMLElement>("button, a");
    return [...all].find((e) => words(e) === name);
  };
  const click = (name: string, within?: Element) => {
    control(name, within)!.click();
    flushSync();
  };
  const card = () => target.querySelector(".block.hand_over");
  const view = () => document.querySelector<HTMLDialogElement>("dialog.live");
  const doing = () => words(view()?.querySelector("[role=status]"));
  return { target, card, view, doing, control, click };
}

describe("the browser's live view, on the fake", () => {
  it("watches a browser call's tab, and answers a hand-over", {
    timeout: 60_000,
  }, async () => {
    const { target, card, view, doing, control, click } =
      await start("browser_hand_over");
    await until(() => expect(card()).not.toBeNull());
    expect(words(card()!.querySelector("legend"))).toBe(
      "Sign in to shop.example",
    );
    expect([...card()!.querySelectorAll("button")].map(words)).toEqual([
      "Open the browser",
      "Done",
      "I couldn't",
    ]);
    // `browser_open`'s card alone offers to watch.
    const watches = () =>
      [...target.querySelectorAll("button")].filter(
        (b) => words(b) === "Watch",
      );
    await until(() => expect(watches()).toHaveLength(1));

    click("Watch", target);
    await until(() =>
      expect(view()?.querySelector("img")?.getAttribute("src")).toMatch(
        /^blob:/,
      ),
    );
    expect(words(view())).toContain("Sign in · Shop");
    expect(words(view())).toContain("shop.example");
    expect(doing()).toBe("Watching");
    view()!.querySelector<HTMLButtonElement>("[aria-label=Close]")!.click();
    await until(() => expect(view()).toBeNull());

    // The chat's header opens the same view.
    const head = document.querySelector(".chat-head")!;
    expect(control("Browser", head)?.getAttribute("aria-label")).toBe(
      "See the agent's browser",
    );
    click("Browser", head);
    await until(() => expect(doing()).toBe("Watching"));
    view()!.querySelector<HTMLButtonElement>("[aria-label=Close]")!.click();
    await until(() => expect(view()).toBeNull());

    // Beside it, "Desktop" opens the cloud home's desktop, which the fake
    // hasn't.
    const desktop = () =>
      document.querySelector<HTMLDialogElement>("dialog.desktop");
    click("Desktop", head);
    await until(() =>
      expect(words(desktop())).toContain("The fake has no desktop."),
    );
    desktop()!.querySelector<HTMLButtonElement>("[aria-label=Close]")!.click();
    await until(() => expect(desktop()).toBeNull());

    click("I couldn't", card()!);
    await until(() =>
      expect(words(target)).toContain(
        "No matter. I'll leave the order until you can sign in.",
      ),
    );
    expect(control("Open the browser", card()!)).toBeUndefined();
    expect(control("I couldn't", card()!)?.getAttribute("aria-pressed")).toBe(
      "true",
    );
  });

  it("opens the browser from the card, taking control from another device", {
    timeout: 60_000,
  }, async () => {
    const { card, view, doing, control, click } =
      await start("browser_elsewhere");
    await until(() => expect(card()).not.toBeNull());
    click("Open the browser", card()!);
    await until(() => expect(doing()).toBe("You have control"));
    expect(view()?.querySelector("img")?.getAttribute("src")).toMatch(/^blob:/);
    expect(control("Give back", view()!)).toBeDefined();

    click("Give back", view()!);
    await until(() => expect(doing()).toBe("Watching"));
  });
});
