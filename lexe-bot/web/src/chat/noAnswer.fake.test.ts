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

describe("a turn that ends on a thought alone, on the fake", () => {
  it("says no answer came back under the thought, and tries again", {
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

    // The fake's agent only thinks about a message with "ponder" in it.
    const text = "Ponder it over";
    dispatch({ kind: "send", chat: null, text, model: null });
    const note = () => target.querySelector(".block.turn_end");
    await until(() =>
      expect(words(note())).toBe("No answer came back. Try again"),
    );
    const thought = target.querySelector(".block.reasoning");
    const after = thought?.compareDocumentPosition(note()!);
    expect(after! & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    // Try again runs the turn again from its message: a second version,
    // which thinks alone too.
    note()!.querySelector("button")!.click();
    await until(() => expect(words(note())).toContain("2 / 2"));
    expect(words(note())).toContain("No answer came back.");
  });
});
