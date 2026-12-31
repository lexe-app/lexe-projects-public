// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

const until = (check: () => void, timeout = 20_000) =>
  vi.waitFor(check, { timeout, interval: 10 });

type HappyDom = {
  happyDOM: { setViewport(viewport: { width: number }): void };
};
const { happyDOM } = window as unknown as HappyDom;
const originalWidth = window.innerWidth;

afterEach(() => {
  document.body.replaceChildren();
  happyDOM.setViewport({ width: originalWidth });
});

describe("a page that a chat links, on the fake", () => {
  it("follows a chat page across turns and leaves Files to the reader", {
    timeout: 90_000,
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
    const homeId = chat.home;
    const home = views.homes.find((h) => h.id === homeId);
    expect(home?.name).toBe("Cloud");

    const target = document.body.appendChild(document.createElement("div"));
    const { navigate, chatPath, openPane, filesPath } = await import(
      "../lib/router.svelte"
    );
    const { openPage } = await import("../files/openPage");
    // Wide, so that the chat's pages open in tabs beside it.
    happyDOM.setViewport({ width: 1440 });
    navigate(chatPath(chat.id));
    const SidePane = (await import("../main/SidePane.svelte")).default;
    const viewer = mount(SidePane, { target });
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

    const client = await (await import("../lib/views.svelte")).connected();
    const file = () => views.homes.find((h) => h.id === chat.home)?.files.file;
    const path = "artifacts/plan.html";
    const write = (at: string, html: string) =>
      client.writeFile(
        chat.home,
        at,
        null,
        0,
        new TextEncoder().encode(html),
        true,
        true,
      );

    const binary = () =>
      client.writeFile(homeId, path, null, 0, Uint8Array.of(255), true, true);
    const edited = "<h1>Lisbon in April</h1>";
    const dialog = () => document.querySelector("dialog.page-dialog");
    async function opens(link: HTMLElement, asked: string) {
      link.click();
      await until(() => {
        flushSync();
        const shows = dialog()?.textContent?.replace(/\s+/g, " ");
        const why = `${shows}; the file's view: ${JSON.stringify(file())}`;
        expect(dialog()?.querySelector("iframe"), why).toBeTruthy();
      });
      expect(dialog()?.querySelector(".name bdi")?.textContent).toBe(
        "plan.html",
      );
      expect(file()).toMatchObject({
        page_chat: chat.id,
        asked_path: asked,
        path,
      });
      const frame = dialog()!.querySelector("iframe")!;
      const window = { postMessage: vi.fn() };
      Object.defineProperty(frame, "contentWindow", { value: window });
      const source = window as unknown as MessageEventSource;
      const ready = { kind: "ready" };
      dispatchEvent(
        new MessageEvent("message", { data: ready, origin: "null", source }),
      );
      expect(window.postMessage).toHaveBeenCalledExactlyOnceWith(edited, "*");
      return frame;
    }

    /** Closes each tab, which hides the panel. */
    async function close() {
      const each = dialog()!.querySelectorAll<HTMLElement>(".tab .close");
      for (const x of each) x.click();
      await until(() => {
        expect(dialog()).toBeNull();
        expect(file()).toBeNull();
      });
    }

    // With no copy, only the open page can supply the watched hash.
    // Seed it before opening so a change of hash cannot rearm the
    // fake's watch while the retry below is in flight.
    dispatch({ kind: "set_file_cache", size: "off" });
    await write(path, edited);
    await opens(link("your slides"), `~/${path}`);
    await close();
    const original = await opens(link("View page"), `./${path}`);
    await binary();
    await until(() => expect(file()?.refresh_error).toBeTruthy());
    expect(dialog()!.querySelector("iframe")).toBe(original);

    // The fake drops its watch on Gone. A failed personal retry must
    // still leave the page able to recover at turn end.
    await client.removeFile(homeId, path, false);
    await until(() => expect(file()?.newer).toBe("gone"));
    expect(file()?.refresh_error).toBeFalsy();
    expect(file()?.state).toMatchObject({ kind: "text", text: edited });
    expect(dialog()!.querySelector("iframe")).toBe(original);
    const retry = dialog()!.querySelector<HTMLButtonElement>(
      "[role=status] button",
    );
    expect(retry?.textContent).toContain("Try again");
    retry!.click();
    await until(() => expect(file()?.refresh_error).toBeTruthy());
    expect(file()?.state).toMatchObject({ kind: "text", text: edited });
    expect(dialog()!.querySelector("iframe")).toBe(original);

    // Queue a follow-up before the slides turn ends. The new page
    // must arrive even while the next turn waits for approval.
    const send = (text: string) =>
      dispatch({ kind: "send", chat: chat.id, text, model: null });
    const again = "Make me slides again";
    send(again);
    await until(() =>
      expect(last("user")?.content).toMatchObject({ text: again }),
    );
    send("Check the dates");
    await until(() =>
      expect(last("pending_send")?.content).toMatchObject({
        text: "Check the dates",
      }),
    );
    await until(() => {
      expect(views.chat?.run).toBe("waiting_approval");
      expect(file()?.state).toMatchObject({
        kind: "text",
        text: expect.stringContaining("<h1>Lisbon in March</h1>"),
      });
      expect(file()?.refresh_error).toBeFalsy();
      expect(dialog()?.querySelector("iframe")).toBeTruthy();
    });
    const recovered = dialog()!.querySelector("iframe");
    expect(recovered).not.toBe(original);
    const approval = last("approval")?.content;
    if (approval?.kind !== "approval") throw Error("Expected an approval");
    expect(approval.state.kind).toBe("asked");
    dispatch({
      kind: "approve",
      chat: chat.id,
      call: approval.call,
      allow: false,
    });
    await until(() => {
      expect(views.chat?.run).toBe("idle");
      expect(last("pending_send")).toBeUndefined();
      expect(last("approval")?.content).toMatchObject({
        call: approval.call,
        state: { kind: "answered", allow: false },
      });
    });
    expect(dialog()!.querySelector("iframe")).toBe(recovered);

    // A watch alone can also replace the frame.
    await write(path, edited);
    await until(() =>
      expect(file()?.state).toMatchObject({ kind: "text", text: edited }),
    );
    expect(dialog()!.querySelector("iframe")).toBeTruthy();
    expect(dialog()!.querySelector("iframe")).not.toBe(recovered);

    // Switch while another open is pending. Only the last choice can show.
    const session = views.session;
    if (session?.kind !== "ready") throw Error("Expected a signed-in session");
    const other = "artifacts/other.html";
    await write(other, "<h1>Porto</h1>");
    openPage(homeId, `~/${path}`);
    flushSync();
    openPage(homeId, other);
    flushSync();
    expect(dialog()?.querySelector("iframe")).toBeNull();
    await until(() => {
      expect(file()?.state).toMatchObject({
        kind: "text",
        text: "<h1>Porto</h1>",
      });
      expect(dialog()?.querySelector(".name bdi")?.textContent).toBe(
        "other.html",
      );
      expect(dialog()?.querySelector("iframe")).toBeTruthy();
    });
    await close();

    // Files owns its own read. Its viewer leaves the new version for the reader.
    navigate(filesPath(homeId, "artifacts", path));
    dispatch({ kind: "read_file", home: homeId, path });
    await until(() =>
      expect(file()?.state).toMatchObject({ kind: "text", text: edited }),
    );
    openPane({ kind: "page", home: homeId, path }, session.account.number);
    flushSync();
    const inFiles = dialog()?.querySelector("iframe");
    expect(inFiles).toBeTruthy();
    await binary();
    await until(() => expect(file()?.newer).toBe("changed"));
    expect(file()?.state).toMatchObject({ kind: "text", text: edited });
    expect(dialog()?.querySelector("iframe")).toBe(inFiles);

    // Opening that exact path from chat must never capture Files' text.
    dialog()!.querySelector<HTMLElement>("[aria-label='Close']")!.click();
    await until(() => expect(dialog()).toBeNull());
    expect(file()?.state).toMatchObject({ kind: "text", text: edited });
    navigate(chatPath(chat.id));
    openPage(homeId, path);
    flushSync();
    expect(dialog()?.querySelector("iframe")).toBeNull();
    await until(() => {
      expect(file()?.page_chat).toBe(chat.id);
      expect(file()?.state.kind).toBe("binary");
      expect(dialog()?.textContent).toContain("Open in Files");
    });
    expect(dialog()?.textContent).not.toContain("Download");
    expect(dialog()?.querySelector("iframe")).toBeNull();
    await close();
    await unmount(viewer);
  });

  it("shows the sleeping home until a queued opening can finish", {
    timeout: 60_000,
  }, async () => {
    vi.resetModules();
    const { views, dispatch } = await startFake("files_asleep");
    const { flushSync, mount, unmount } = await import("svelte");
    const PageView = (await import("../files/PageView.svelte")).default;
    const client = await (await import("../lib/views.svelte")).connected();
    const cloud = () => views.homes.find((h) => h.selected)!;
    await until(() => expect(cloud()?.state.kind).toBe("asleep"));
    const home = cloud().id;
    const path = "missing.html";
    const chat = views.chats.find(
      (c) => c.home === home && c.run === "idle",
    )!.id;
    dispatch({ kind: "open_chat", chat });
    await until(() => expect(views.chat?.id).toBe(chat));
    const target = document.body.appendChild(document.createElement("div"));
    const viewer = mount(PageView, {
      target,
      props: { home, path, chat, onclose() {} },
    });
    flushSync();
    dispatch({ kind: "open_page", home, path });
    await until(() => expect(cloud().files.file?.state.kind).toBe("loading"));
    expect(target.textContent).toContain("Cloud is asleep.");
    expect(target.querySelector("iframe")).toBeNull();

    dispatch({ kind: "wake", home });
    await until(
      () => expect(cloud().files.file?.state.kind).toBe("failed"),
      40_000,
    );
    expect(target.querySelector("[role=alert]")).toBeTruthy();
    expect(target.querySelector("iframe")).toBeNull();
    await client.writeFile(
      home,
      path,
      null,
      0,
      new TextEncoder().encode("Back online"),
      true,
      true,
    );
    target.querySelector<HTMLButtonElement>("[role=alert] button")!.click();
    await until(() =>
      expect(cloud().files.file?.state).toMatchObject({
        kind: "text",
        text: "Back online",
      }),
    );
    expect(target.querySelector("iframe")).toBeTruthy();
    expect(target.textContent).not.toContain("Cloud is asleep.");
    await unmount(viewer);
  });
});
