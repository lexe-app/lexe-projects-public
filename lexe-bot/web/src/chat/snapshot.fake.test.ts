// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startApp, until } from "../test/app";
import { sizeMessageList } from "../test/list";

vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient: () => new Promise(() => {}),
}));
sizeMessageList();
beforeEach(() => {
  vi.resetModules();
});

const TITLE = "Saturday river walk";
const FIRST = "Help me plan a Saturday walk along the river.";
const LUNCH = "Where could we stop for lunch?";
const MORE_REPLY = "More for this reply";
const MORE_MESSAGE = "More for this message";

function button(name: string, root: ParentNode) {
  const found = [...root.querySelectorAll("button")].find(
    (el) => el.textContent?.trim() === name,
  );
  if (!found) throw new Error(`No button named ${name}`);
  return found;
}

async function dialogNamed(name: string) {
  const find = () =>
    [...document.querySelectorAll("dialog[open]")].find(
      (el) => el.querySelector("h2")?.textContent?.trim() === name,
    );
  await until(() => expect(find()).toBeDefined());
  return find()!;
}

async function start(scenario: FakeScenario = "chat_snapshots", title = TITLE) {
  const app = await startApp(scenario);
  const { chatPath, navigate } = await import("../lib/router.svelte");
  await until(() =>
    expect(app.views.chats.some((c) => c.title === title)).toBe(true),
  );
  const chat = app.views.chats.find((c) => c.title === title)!.id;
  const goToChat = () => navigate(chatPath(chat));
  goToChat();
  await until(() => expect(app.views.chat?.id).toBe(chat));
  function menu(label: string, last = true) {
    const buttons = app.target.querySelectorAll<HTMLButtonElement>(
      `[aria-label="${label}"]`,
    );
    const trigger = [...buttons].at(last ? -1 : 0)!;
    trigger.click();
    app.flushSync();
    const items = app.target.querySelector(
      `[role="menu"][aria-label="${label}"]`,
    )!;
    return { trigger, items };
  }
  const review = async (label = MORE_REPLY) => {
    await until(() =>
      expect(
        app.views.homes.some(
          (home) => home.id === app.views.chat?.home && home.shares_snapshots,
        ),
      ).toBe(true),
    );
    const { trigger, items } = menu(label);
    button("Share snapshot", items).click();
    const dialog = await dialogNamed("Share snapshot");
    const boxes = [...dialog.querySelectorAll<HTMLInputElement>("input")];
    return {
      dialog,
      boxes,
      trigger,
      text: () => dialog.querySelector("pre")?.textContent,
    };
  };
  const copies = () =>
    app.views.session?.kind === "ready"
      ? (app.views.session.account.shares ?? [])
      : [];
  return { ...app, chat, menu, review, navigate, goToChat, copies };
}

describe("chat snapshots", () => {
  it("omits the action on a home without snapshot publication", {
    timeout: 30_000,
  }, async () => {
    const app = await start("signed_in", "Tidy Downloads");
    await until(() =>
      expect(
        app.target.querySelector(`[aria-label="${MORE_REPLY}"]`),
      ).not.toBeNull(),
    );
    const { items } = app.menu(MORE_REPLY);
    expect(items.textContent).not.toContain("Share snapshot");
    app.menu(MORE_REPLY);
    expect(app.menu(MORE_MESSAGE).items.textContent).not.toContain(
      "Share snapshot",
    );
  });

  it("starts at the chosen message, keeps a last tick, and restores focus on Cancel", {
    timeout: 30_000,
  }, async () => {
    const app = await start();
    await app.shows(FIRST);
    const { dialog, boxes, trigger, text } = await app.review(MORE_MESSAGE);
    const cancel = button("Cancel", dialog);
    expect(document.activeElement).toBe(cancel);
    expect(boxes.map((box) => box.checked)).toEqual([
      true,
      true,
      true,
      true,
      true,
    ]);
    expect(text()).toContain(FIRST);
    expect(text()).toContain(LUNCH);
    expect(text()).not.toContain("Meet at **10 am");
    expect(dialog.textContent).toContain(
      "Anyone with the link can read this copy.",
    );
    expect(dialog.textContent).toContain(
      "Attachments, files and tool steps are left out.",
    );

    boxes[2].click();
    await until(() => expect(text()).not.toContain(LUNCH));
    expect(dialog.querySelector('[role="status"]')?.textContent).toContain(
      "4 of 5 messages",
    );
    for (const box of [boxes[1], boxes[3], boxes[4]]) {
      box.click();
      await until(() => expect(box.checked).toBe(false));
    }
    await until(() =>
      expect(dialog.querySelector('[role="status"]')?.textContent).toContain(
        "1 of 5 messages",
      ),
    );
    expect(boxes[0].disabled).toBe(true);
    boxes[0].click();
    expect(boxes[0].checked).toBe(true);

    cancel.click();
    await until(() => expect(dialog.isConnected).toBe(false));
    expect(document.activeElement).toBe(trigger);
    expect(app.copies()).toHaveLength(0);
    expect(
      (await app.review(MORE_MESSAGE)).boxes.every((box) => box.checked),
    ).toBe(true);
  });

  it("holds the exact preview and ticks while a reply arrives", {
    timeout: 30_000,
  }, async () => {
    const app = await start();
    await app.shows(FIRST);
    const { boxes, text } = await app.review();
    expect(boxes).toHaveLength(6);
    const before = text();
    const seen = new Set(app.views.blocks.items.map((block) => block.key));
    app.dispatch({
      kind: "send",
      chat: app.chat,
      text: "quick thanks",
      attachments: [],
      model: null,
      effort: null,
    });
    await until(() =>
      expect(
        app.views.blocks.items.some(
          (block) =>
            !seen.has(block.key) &&
            block.content.kind === "assistant" &&
            !block.content.streaming,
        ),
      ).toBe(true),
    );
    expect(text()).toBe(before);
    boxes[0].click();
    await until(() => expect(text()).not.toContain(FIRST));
    expect(text()).not.toContain("quick thanks");
    expect(text()).toContain("Meet at **10 am");
  });

  it("keeps the review and selection when the home refuses publication", {
    timeout: 30_000,
  }, async () => {
    const app = await start("chat_snapshot_fails");
    await app.shows(FIRST);
    const { dialog, boxes, text } = await app.review();
    boxes[2].click();
    await until(() => expect(text()).not.toContain(LUNCH));
    const before = text();
    button("Share", dialog).click();
    await until(() =>
      expect(dialog.querySelector('[role="alert"]')?.textContent).toContain(
        "Couldn't share",
      ),
    );
    expect(boxes[2].checked).toBe(false);
    expect(text()).toBe(before);
    expect(app.copies()).toHaveLength(0);
    expect(button("Share", dialog).getAttribute("aria-disabled")).toBe("false");
  });

  it("copies the published link and stops copies from chat and Account settings", {
    timeout: 30_000,
  }, async () => {
    const app = await start();
    await app.shows(FIRST);
    const clipboard = vi
      .spyOn(navigator.clipboard, "writeText")
      .mockResolvedValue(undefined);
    const publish = async () => {
      const { dialog, trigger } = await app.review();
      button("Share", dialog).click();
      await dialogNamed("Snapshot shared");
      const copy = button("Copy link", dialog);
      expect(document.activeElement).toBe(copy);
      copy.click();
      expect(clipboard.mock.calls.at(-1)?.[0] === app.copies()[0]?.link).toBe(
        true,
      );
      expect(dialog.innerHTML.includes("#k=")).toBe(false);
      button("Done", dialog).click();
      await until(() => expect(dialog.isConnected).toBe(false));
      expect(document.activeElement).toBe(trigger);
    };
    const stop = async (root: ParentNode) => {
      button("Stop sharing", root).click();
      const confirm = await dialogNamed("Stop sharing this snapshot?");
      button("Stop sharing", confirm).click();
      await until(() => expect(app.copies()).toHaveLength(0));
    };

    await publish();
    const { items } = app.menu("Chat actions");
    button("Shared links", items).click();
    const links = await dialogNamed("Shared links");
    expect(links.textContent).toContain("Chat snapshot");
    expect(button("Copy link", links)).toBeDefined();
    await stop(links);
    button("Done", links).click();

    await publish();
    app.navigate("/settings?detail=shared_links");
    await app.shows("Stop sharing");
    expect(app.text()).toContain("Chat snapshot");
    expect(app.text()).toContain(TITLE);
    expect(button("Copy link", app.target)).toBeDefined();
    await stop(app.target);
    await until(() => expect(app.text()).not.toContain("Chat snapshot"));
  });
});
