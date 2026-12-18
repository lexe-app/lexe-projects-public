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

describe("a regenerated turn of replies and calls, on the fake", () => {
  it("shows its versions once, under its last reply", {
    timeout: 60_000,
  }, async () => {
    vi.resetModules();
    const { views, dispatch } = await startFake("signed_in");
    // The app, after the fake, so that both use the same Svelte and views.
    const { flushSync, mount, unmount } = await import("svelte");
    const Main = (await import("../main/Main.svelte")).default;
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

    const replies = () => [...target.querySelectorAll(".block.assistant")];
    const regenerate = () =>
      replies()
        .at(-1)
        ?.querySelector<HTMLButtonElement>("[aria-label='Regenerate reply']");
    // The fake's turn replies, runs a command, replies again and asks to
    // write a file: turning that down ends it with a third reply.
    const turnDown = async () => {
      let call = "";
      await until(() => {
        const asked = views.blocks.items.find(
          ({ content }) =>
            content.kind === "approval" && content.state.kind === "asked",
        );
        if (asked?.content.kind !== "approval") throw new Error("No ask");
        call = asked.content.call;
      });
      const chat = views.blocks.chat ?? "";
      dispatch({ kind: "approve", chat, call, allow: false });
      await until(() => {
        expect(views.chat?.run).toBe("idle");
        expect(regenerate()).toBeTruthy();
      });
    };

    dispatch({ kind: "send", chat: null, text: "My notes", model: null });
    await turnDown();
    expect(replies().length).toBe(3);
    expect(target.querySelector(".branches")).toBeNull();

    // Only the new turn asks again.
    regenerate()?.click();
    await turnDown();
    const versions = () => [...target.querySelectorAll(".branches")];
    expect(versions().map(words)).toEqual(["Version 2 / 2"]);
    expect(versions()[0].closest(".block")).toBe(replies().at(-1));

    versions()[0]
      .querySelector<HTMLButtonElement>("[aria-label='Previous version']")
      ?.click();
    await until(() => expect(versions().map(words)).toEqual(["Version 1 / 2"]));
    expect(replies().length).toBe(3);
    expect(versions()[0].closest(".block")).toBe(replies().at(-1));
  });
});
