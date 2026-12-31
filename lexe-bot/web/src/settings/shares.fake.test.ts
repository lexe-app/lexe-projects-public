// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  FakeScenario,
  Intent,
  ShareView,
} from "../../wasm/lexe_bot_wasm.js";
import { when } from "../lib/format";
import { startApp, until } from "../test/app";

vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient: () => new Promise(() => {}),
  trashNote: (await import("../../wasm/lexe_bot_wasm.js")).trashNote,
}));

beforeEach(() => {
  vi.resetModules();
  // Give the virtual chat list room to show the whole short conversation.
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(
    function (this: HTMLElement) {
      return this.classList.contains("scroller") ? 2000 : 0;
    },
  );
});
afterEach(() => {
  vi.restoreAllMocks();
});

function button(name: string, root: ParentNode = document) {
  return [...root.querySelectorAll("button")].find(
    (b) => b.textContent?.trim() === name,
  );
}

async function answer(label: string) {
  await until(() => expect(document.querySelector("dialog")?.open).toBe(true));
  const dialog = document.querySelector("dialog")!;
  button(label, dialog)!.click();
  await until(() => expect(dialog.isConnected).toBe(false));
}

async function start(path: string, scenario: FakeScenario = "shared_links") {
  const app = await startApp(scenario, path);
  const { target, views, flushSync } = app;
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  const { chatPath, navigate } = await import("../lib/router.svelte");
  const intents = vi.spyOn(Client.prototype, "dispatch");
  const sent = (kind: Intent["kind"]) =>
    intents.mock.calls.map(([i]) => i as Intent).filter((i) => i.kind === kind);
  const clipboard = vi
    .spyOn(navigator.clipboard, "writeText")
    .mockResolvedValue(undefined);
  const shares = () =>
    views.session?.kind === "ready" ? (views.session.account.shares ?? []) : [];
  const record = (name: string) => shares().find((s) => s.file_name === name)!;
  const chat = (title: string) => {
    const summary = views.chats.find((c) => c.title === title)!;
    navigate(chatPath(summary.id));
  };
  function menu(name: string) {
    target
      .querySelector<HTMLElement>(`[aria-label="More for ${name}"]`)!
      .click();
    flushSync();
  }
  function copy(share: ShareView, root: ParentNode) {
    const count = clipboard.mock.calls.length;
    button("Copy link", root)!.click();
    flushSync();
    // Even a failed assertion mustn't print the link.
    expect(clipboard.mock.calls.length).toBe(count + 1);
    expect(clipboard.mock.calls.at(-1)?.[0] === share.link).toBe(true);
    const html = document.body.innerHTML;
    expect(html.includes("#k=")).toBe(false);
    expect(
      shares().some((s) => html.includes(s.link) || html.includes(s.id)),
    ).toBe(false);
  }
  return { ...app, sent, clipboard, record, chat, navigate, menu, copy };
}

describe("Shared links", () => {
  it("leaves Files, Account and approved calls alone by default", {
    timeout: 60_000,
  }, async () => {
    const app = await start("/files", "signed_in");
    const unchanged = () => {
      expect(button("Share")).toBeUndefined();
      expect(button("Copy link")).toBeUndefined();
      expect(app.text()).not.toContain("Shared links");
      expect(app.text()).not.toContain("Link unavailable.");
    };
    await app.shows("Wake now");
    app.click("Wake now");
    await vi.waitFor(() => expect(app.text()).toContain("data.csv"), {
      timeout: 40_000,
    });
    app.menu("data.csv");
    expect(button("Download")).toBeDefined();
    unchanged();
    app.navigate("/settings");
    await app.shows("Delete account");
    unchanged();
    app.chat("Weekly report");
    await until(() =>
      expect(app.target.querySelector(".block.tool_call") !== null).toBe(true),
    );
    unchanged();
  });

  it("asks before sharing a file, waits, then copies the new link", {
    timeout: 30_000,
  }, async () => {
    const app = await start("/files");
    await app.shows("data.csv");
    app.menu("notes");
    expect(button("Rename")).toBeDefined();
    expect(button("Share")).toBeUndefined();
    app.menu("notes");
    const ask = () => {
      app.menu("data.csv");
      app.click("Share");
      const dialog = document.querySelector("dialog")!;
      expect(dialog.textContent).toContain("Share data.csv?");
      expect(dialog.textContent).toContain(
        "Anyone with the link can read this copy.",
      );
    };
    ask();
    await answer("Cancel");
    expect(app.sent("share_file").length).toBe(0);
    ask();
    expect(app.sent("share_file").length).toBe(0);
    await answer("Share");
    await app.shows("Sharing data.csv…");
    const home = app.views.homes.find((h) => h.name === "Cloud")!;
    expect(app.sent("share_file")).toEqual([
      { kind: "share_file", home: home.id, path: "data.csv" },
    ]);
    app.menu("server.log");
    expect(button("Share")?.disabled).toBe(true);
    await app.shows("Copy link");
    expect(app.clipboard.mock.calls.length).toBe(0);
    const result = app.target.querySelector(".callout.shared")!;
    expect(result.querySelector(".title")?.textContent).toBe("Shared data.csv");
    await app.shows("You can stop sharing in Shared links.");
    app.copy(app.record("data.csv"), result);
    const link = result.querySelector("a")!;
    expect(link.textContent?.trim()).toBe("Shared links");
    link.click();
    await app.shows("Stop sharing");
    expect(location.pathname + location.search).toBe(
      "/settings?detail=shared_links",
    );

    app.navigate("/files");
    await app.shows("Shared data.csv");
    app.click("Dismiss");
    app.navigate("/settings?detail=shared_links");
    await app.shows("Stop sharing");
    app.navigate("/files");
    await app.shows("server.log");
    expect(app.text()).not.toContain("Shared data.csv");
  });

  it("shows the home's reason when a file can't be shared", {
    timeout: 30_000,
  }, async () => {
    const app = await start("/files");
    await app.shows("server.log");
    app.menu("server.log");
    app.click("Share");
    await answer("Share");
    const why = "The copy was not shared. The file could not be read.";
    await app.shows(why);
    expect(
      app.target.querySelector(".callout[role=alert]")?.textContent,
    ).toContain(why);
    expect(button("Copy link")).toBeUndefined();
    app.click("Dismiss");
    expect(app.text()).not.toContain(why);

    // A retry of the same file gets its own result.
    app.menu("server.log");
    app.click("Share");
    await answer("Share");
    await app.shows(why);

    app.click("Dismiss");
    app.navigate("/settings?detail=shared_links");
    await app.shows("Stop sharing");
    app.navigate("/files");
    await app.shows("server.log");
    expect(app.text()).not.toContain(why);
  });

  it("copies each approved call's own link and waits for the first sync", {
    timeout: 30_000,
  }, async () => {
    const app = await start("/settings?detail=shared_links");
    await app.shows("summary.md");
    app.chat("Share the notes");
    await app.shows("Anyone with the link can read the shared copy.");
    const approval = app.target.querySelector(".approval")!;
    expect(approval.textContent).toContain("Share this file");
    expect(approval.textContent).toContain("interview.txt");
    expect(button("Always allow", approval)).toBeUndefined();
    expect(button("Copy link", approval)).toBeUndefined();
    expect(button("Deny", approval)).toBeDefined();
    button("Allow", approval)!.click();
    await until(() => {
      expect(app.views.chat?.run).toBe("idle");
      expect(app.record("interview.txt") !== undefined).toBe(true);
    });
    app.flushSync();
    const cards = [...app.target.querySelectorAll(".block.tool_call")];
    expect(cards.length).toBe(2);
    expect(app.clipboard.mock.calls.length).toBe(0);
    for (const name of ["summary.md", "interview.txt"]) {
      const card = cards.find((e) => e.textContent?.includes(name))!;
      expect(card.querySelector(".action")?.textContent?.trim()).toBe("Shared");
      app.copy(app.record(name), card);
    }

    // Replay can show the cards before it has read any links.
    const { session } = app.views;
    if (session?.kind !== "ready") throw new Error("Not signed in");
    const { account } = session;
    for (const first_sync of [true, false]) {
      app.views.session = {
        ...session,
        account: {
          ...account,
          shares: [],
          sync: { ...account.sync, first_sync },
        },
      };
      app.flushSync();
      expect(button("Copy link")).toBeUndefined();
      expect(app.text().includes("Link unavailable.")).toBe(!first_sync);
    }
  });

  it("confirms the displayed revision and leaves an offline stop waiting", {
    timeout: 30_000,
  }, async () => {
    const app = await start("/settings?detail=shared_links");
    await app.shows("Stop sharing");
    const rows = () => [...app.target.querySelectorAll(".detail .line-head")];
    const [cloud, laptop] = rows();
    const share = app.record("summary.md");
    expect(cloud.textContent).toContain("summary.md");
    expect(cloud.textContent).toContain(`Cloud · ${when(share.published_at)}`);
    expect(laptop.textContent).toContain("Work laptop");
    const notice =
      "This link stays live until the computer that shared it is back and stops sharing.";
    expect(laptop.textContent).not.toContain(notice);
    expect(laptop.textContent).not.toContain("Stopping…");
    app.copy(share, cloud);
    const stop = () => button("Stop sharing", cloud)!.click();
    stop();
    const dialog = document.querySelector("dialog")!;
    expect(dialog.textContent).toContain("Stop sharing summary.md?");
    expect(dialog.textContent).toContain(
      "The link will stop working. Anyone who already saved a copy keeps it.",
    );
    await answer("Cancel");
    expect(app.sent("stop_share").length).toBe(0);
    stop();
    await answer("Stop sharing");
    await until(() => expect(rows().length).toBe(1));
    const intent = app.sent("stop_share")[0];
    expect(
      intent.kind === "stop_share" &&
        intent.id === share.id &&
        intent.revision === share.revision,
    ).toBe(true);
    expect(app.text()).not.toContain("summary.md");
    button("Stop sharing", laptop)!.click();
    await until(() =>
      expect(document.querySelector("dialog")?.open).toBe(true),
    );
    const warning = document.querySelector("dialog")!;
    expect(warning.textContent).toContain("Stop sharing terms.txt?");
    expect(warning.textContent).toContain(
      `${notice} Anyone who already saved a copy keeps it.`,
    );
    await answer("Stop sharing");
    await app.shows(`Stopping… ${notice}`);
    expect(button("Copy link", laptop)).toBeUndefined();
    expect(button("Stop sharing", laptop)).toBeUndefined();
    app.chat("Share the notes");
    await app.shows("Link unavailable.");
    expect(button("Copy link")).toBeUndefined();
  });

  it("explains sharing when only the home is present", {
    timeout: 30_000,
  }, async () => {
    const app = await start("/settings?detail=shared_links");
    await app.shows("Stop sharing");
    const { session, homes } = app.views;
    if (session?.kind !== "ready") throw new Error("Not signed in");
    app.views.homes = [];
    app.flushSync();
    expect(app.text()).toContain("Stop sharing");
    expect(app.text()).toContain("Home unavailable");
    app.views.homes = homes;
    app.views.session = {
      ...session,
      account: { ...session.account, shares: [] },
    };
    app.flushSync();
    expect(app.text()).toContain(
      "In Files, open a file’s menu and choose Share.",
    );
    expect(button("Copy link")).toBeUndefined();
    expect(button("Stop sharing")).toBeUndefined();
  });
});
