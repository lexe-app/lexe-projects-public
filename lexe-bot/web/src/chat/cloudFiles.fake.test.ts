// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

const until = (check: () => void, timeout = 20_000) =>
  vi.waitFor(check, { timeout, interval: 10 });

afterEach(() => {
  document.body.replaceChildren();
});

describe("cloud file tools' calls, on the fake", () => {
  it("name the drive each call was at", {
    timeout: 60_000,
  }, async () => {
    vi.resetModules();
    const { views, dispatch } = await startFake("files_connected");
    // The rows, after the fake, so that all use the same Svelte and views.
    const { flushSync, mount } = await import("svelte");
    const ToolCall = (await import("./ToolCall.svelte")).default;
    await until(() => expect(views.chats.length).toBeGreaterThan(0));
    const plan = views.chats.find((c) => c.title === "Lisbon's plan")!;
    dispatch({ kind: "open_chat", chat: plan.id });

    const calls = () =>
      views.blocks.items.flatMap(({ content }) =>
        content.kind === "tool_call" ? [content] : [],
      );
    await until(() => expect(calls()).toHaveLength(4));
    const target = document.body.appendChild(document.createElement("div"));
    for (const content of calls()) {
      const props = { key: content.node, chat: plan.id, content };
      mount(ToolCall, { target, props });
    }
    flushSync();
    const actions = [...target.querySelectorAll(".action")].map(
      (e) => e.textContent,
    );
    expect(actions).toEqual([
      "Searched Dropbox",
      "Read from Dropbox",
      "Saved from Dropbox",
      "Uploaded to Google Drive",
    ]);
  });
});
