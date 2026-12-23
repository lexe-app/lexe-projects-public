// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

const until = (check: () => void, timeout = 20_000) =>
  vi.waitFor(check, { timeout, interval: 10 });

afterEach(() => {
  document.body.replaceChildren();
});

describe("a page that a chat links, on the fake", () => {
  it("opens from the reply's link and from the call's, as each spells it", {
    timeout: 60_000,
  }, async () => {
    vi.resetModules();
    const { views, dispatch } = await startFake("signed_in");
    // The blocks, after the fake, so that all use the same Svelte and views.
    const { flushSync, mount, unmount } = await import("svelte");
    const BlockView = (await import("./BlockView.svelte")).default;
    await until(() => expect(views.session?.kind).toBe("ready"));

    // The agent writes `./artifacts/plan.html`, then links it as
    // `~/artifacts/plan.html`. "Cloud" answers a read of either as
    // `artifacts/plan.html`, as a cloud home does.
    const text = "Make me slides";
    dispatch({ kind: "send", chat: null, text, model: null });
    const last = (kind: string) =>
      views.blocks.items.findLast((block) => block.content.kind === kind);
    await until(() => {
      expect(last("tool_call")?.content).toMatchObject({ status: "done" });
      expect(last("assistant")).toBeDefined();
      expect(views.chat?.run).toBe("idle");
    });
    const chat = views.chat!;
    const home = views.homes.find((h) => h.id === chat.home);
    expect(home?.name).toBe("Cloud");

    const target = document.body.appendChild(document.createElement("div"));
    const { navigate, chatPath } = await import("../lib/router.svelte");
    navigate(chatPath(chat.id));
    const PageDialog = (await import("../files/PageDialog.svelte")).default;
    const viewer = mount(PageDialog, { target });
    for (const block of [last("tool_call")!, last("assistant")!]) {
      const props = {
        block,
        chat: chat.id,
        running: false,
        endsTurn: true,
        effectsAfter: () => [],
        effectsAfterMessage: () => [],
      };
      mount(BlockView, { target, props });
    }
    flushSync();
    const link = (name: string) =>
      [...target.querySelectorAll("a")].find((a) =>
        a.textContent?.includes(name),
      )!;

    // Opens the page by `link`, sees the frame get the page's text, and
    // closes it.
    const dialog = () => document.querySelector("dialog.page-dialog");
    async function opens(link: HTMLElement) {
      link.click();
      await until(() => {
        flushSync();
        const shows = dialog()?.textContent?.replace(/\s+/g, " ");
        const file = views.homes.find((h) => h.id === chat.home)?.files.file;
        const why = `${shows}; the file's view: ${JSON.stringify(file)}`;
        expect(dialog()?.querySelector("iframe"), why).toBeTruthy();
      });
      expect(dialog()?.querySelector(".name bdi")?.textContent).toBe(
        "plan.html",
      );
      expect(location.hash).toMatch(/^#page=(~|\.)\/artifacts\/plan.html$/);
      const frame = dialog()!.querySelector("iframe")!;
      const window = { postMessage: vi.fn() };
      Object.defineProperty(frame, "contentWindow", { value: window });
      const source = window as unknown as MessageEventSource;
      const ready = { kind: "ready" };
      dispatchEvent(
        new MessageEvent("message", { data: ready, origin: "null", source }),
      );
      expect(window.postMessage).toHaveBeenCalledExactlyOnceWith(
        expect.stringContaining("<h1>Lisbon in March</h1>"),
        "*",
      );
      dialog()!.querySelector<HTMLElement>("[aria-label='Close']")!.click();
      await until(() => {
        expect(dialog()).toBeNull();
        expect(
          views.homes.find((h) => h.id === chat.home)?.files.file,
        ).toBeNull();
      });
    }

    await opens(link("your slides"));
    await opens(link("View page"));
    await unmount(viewer);
  });
});
