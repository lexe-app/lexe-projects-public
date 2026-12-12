// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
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

describe("a turn stopped at its bound, on the fake", () => {
  it("is a quiet note whose one button sends Continue once", {
    timeout: 60_000,
  }, async () => {
    vi.resetModules();
    const { views, dispatch } = await startFake("signed_in");
    // The app, after the fake, so that both use the same Svelte and views.
    const { flushSync, mount, unmount } = await import("svelte");
    const Main = (await import("../main/Main.svelte")).default;
    const { live } = await import("../lib/announce.svelte");
    await until(() => expect(views.credits).not.toBeNull());
    const session = views.session;
    if (session?.kind !== "ready") throw new Error("Not signed in");
    const target = document.body.appendChild(document.createElement("div"));
    const route = { page: "chat", chat: null } as const;
    const app = mount(Main, {
      target,
      props: { route, account: session.account },
    });
    unmountApp = () => unmount(app);
    flushSync();

    const text = "Loop over my notes";
    dispatch({ kind: "send", chat: null, text, model: null });
    const note = () => target.querySelector(".block.turn_end");
    await until(() =>
      expect(words(note())).toBe("Stopped after 200 steps. Continue"),
    );
    await until(() => expect(live.message).toBe("Stopped after 200 steps."));
    // Not an error, and its one button is Continue.
    expect(note()?.querySelector(".callout")).toBeNull();
    const buttons = () => [...note()!.querySelectorAll("button")].map(words);
    expect(buttons()).toEqual(["Continue"]);

    // Two clicks in one tick, as a double click can land before the list
    // redraws, send "Continue" once in that chat, which goes on past the note.
    const chats = views.chats.length;
    const button = note()!.querySelector("button")!;
    button.click();
    button.click();
    const items = () => views.blocks.items;
    const end = () => items().findIndex((b) => b.content.kind === "turn_end");
    const replied = () =>
      items()
        .slice(end() + 1)
        .some(
          ({ content }) => content.kind === "assistant" && !content.streaming,
        );
    await until(() => expect(replied()).toBe(true));
    const sends = items().filter(
      ({ content }) =>
        (content.kind === "pending_send" || content.kind === "user") &&
        content.text === "Continue",
    );
    expect(sends.length).toBe(1);
    expect(views.chats.length).toBe(chats);
    expect(buttons()).toEqual([]);
  });
});
