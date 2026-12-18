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

describe("an edit while the agent writes, on the fake", () => {
  it("stops the answer, then sends the edit", {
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

    // The fake's agent writes a long reply to a message with "long" in it.
    const text = "Tell me something long";
    dispatch({ kind: "send", chat: null, text, model: null });
    const reply = () => target.querySelector(".block.assistant .reply");
    await until(() => expect(reply()?.getAttribute("aria-busy")).toBe("true"));

    // Edit is offered while it writes, and its Send too.
    const message = () => target.querySelector(".block.user");
    const control = (label: string) =>
      message()?.querySelector<HTMLButtonElement>(`[aria-label="${label}"]`);
    expect(control("Edit message")?.disabled).toBe(false);
    control("Edit message")!.click();
    flushSync();
    const field = message()!.querySelector("textarea")!;
    field.value = "Read this quickly";
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    const buttons = [...message()!.querySelectorAll("button")];
    const send = buttons.find((button) => words(button) === "Send");
    expect(send?.disabled).toBe(false);
    message()!.querySelector("form")!.requestSubmit();

    // The edit is a second version, which the agent answers.
    const bubble = () => words(message()?.querySelector(".bubble"));
    await until(() => expect(bubble()).toBe("Read this quickly"));
    await until(() => expect(views.chat?.run).toBe("idle"));
    expect(words(message())).toContain("2 / 2");

    // The first version's answer was stopped.
    control("Previous version")!.click();
    await until(() => expect(bubble()).toBe(text));
    const end = () => words(target.querySelector(".block.turn_end"));
    await until(() => expect(end()).toBe("Stopped"));
  });
});
