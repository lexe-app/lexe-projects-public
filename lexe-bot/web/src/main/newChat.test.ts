// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { AccountView, ChatSummary } from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import Sidebar from "./Sidebar.svelte";

const chat: ChatSummary = {
  id: "c1",
  home: "h1",
  title: "Plan a trip",
  updated_at: 0,
  run: "idle",
  pending: false,
  held: true,
  unread: false,
  bot: null,
  level: null,
};

afterEach(() => {
  views.chats = [];
  views.search = { kind: "off" };
});

/** The sidebar over `page`, its open chat `current`. */
function show(page: "chat" | "files", current: string | null) {
  views.homes = [];
  views.chats = [chat];
  const account = {
    number: "1234 567 894",
    email: null,
    sync: { state: { kind: "live" }, first_sync: false },
    model_consent: true,
  } as unknown as AccountView;
  const { target } = render(Sidebar, {
    account,
    current,
    page,
    onnavigate: () => {},
  });
  /** The search's box and the chats' rows, in order, the marked one starred. */
  return () =>
    [...target.querySelectorAll("input[type=search], .chat > a")].map(
      (e) =>
        (e.getAttribute("aria-label") ?? e.textContent?.trim()) +
        (e.hasAttribute("aria-current") ? "*" : ""),
    );
}

describe("New chat, in the sidebar", () => {
  it("is the first of the chats, under their search", () => {
    const rows = show("chat", null);
    expect(rows()).toEqual(["Search chats", "New chat*", "Plan a trip"]);
  });

  it("is marked only while a new chat shows", () => {
    expect(show("chat", "c1")()[1]).toBe("New chat");
    expect(show("files", null)()[1]).toBe("New chat");
  });

  it("gives its place to the chats found, as the rest do", () => {
    const rows = show("chat", null);
    views.search = { kind: "hits", query: "trip", hits: [], more: false };
    flushSync();
    expect(rows()).toEqual(["Search chats"]);
  });
});
