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

describe("a question, on the fake", () => {
  it("sends the option tapped once, which then stays marked", {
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

    const text = "Help me choose a shirt";
    dispatch({ kind: "send", chat: null, text, model: null });
    const card = () => target.querySelector(".block.question");
    const buttons = () =>
      [...(card()?.querySelectorAll("button") ?? [])].map((b) => ({
        option: words(b),
        live: !b.disabled,
        pressed: b.getAttribute("aria-pressed"),
      }));
    await until(() =>
      expect(buttons().map((b) => b.live)).toEqual([true, true, true]),
    );
    expect(words(card()?.querySelector("legend"))).toBe("Which size?");
    await until(() =>
      expect(live.message).toBe(
        "The agent asks: Which size? Small, Medium, Large.",
      ),
    );

    // Two taps in one tick send "Medium" once, which the fake answers.
    const medium = [...card()!.querySelectorAll("button")][1];
    medium.click();
    medium.click();
    await until(() => expect(words(target)).toContain("Medium it is."));
    const items = () => views.blocks.items;
    const sends = items().filter(
      ({ content }) =>
        (content.kind === "pending_send" || content.kind === "user") &&
        content.text === "Medium",
    );
    expect(sends.length).toBe(1);
    expect(buttons()).toEqual([
      { option: "Small", live: false, pressed: "false" },
      { option: "Medium", live: false, pressed: "true" },
      { option: "Large", live: false, pressed: "false" },
    ]);
  });
});
