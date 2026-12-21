// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type {
  AccountView,
  ChatSummary,
  SyncState,
} from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import Sidebar from "./Sidebar.svelte";

const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();

/**
 * The sidebar, with the sync at `state`, in its first sync or not: what its
 * foot says of it.
 */
function sync(state: SyncState, first_sync = false) {
  views.homes = [];
  const account = {
    number: "1234 567 894",
    email: null,
    sync: { state, first_sync },
    file_cache: "mb100",
    model_consent: true,
  } as unknown as AccountView;
  const { target } = render(Sidebar, {
    account,
    current: null,
    page: "chat",
    onnavigate: () => {},
  });
  const said = target.querySelectorAll(".foot :is(.sync, .sync-words)");
  return { target, lines: [...said].map(words) };
}

describe("the sync, in the sidebar's foot", () => {
  it("says an offline sync's words in the open, and in the tooltip", () => {
    const message = "An account may have at most 32 sockets open at a time";
    const error = { kind: "rate_limited", message } as const;
    const { target, lines } = sync({ kind: "offline", error });
    expect(lines).toEqual(["Offline, retrying", message]);
    // The tooltip has them whole, where the line cuts them.
    const tip = target.querySelector(".sync-words")?.closest("[title]");
    expect(tip?.getAttribute("title")).toBe(message);
  });

  it("says Connecting alone while it connects, and nothing once live", () => {
    expect(sync({ kind: "connecting" }).lines).toEqual(["Connecting"]);
    expect(sync({ kind: "live" }).lines).toEqual([]);
  });
});

describe("the chats, in a first sync", () => {
  const made: ChatSummary = {
    id: "c1",
    home: "h1",
    title: "Plan a trip",
    updated_at: 0,
    run: "queued",
    pending: true,
    held: false,
    unread: false,
    bot: null,
    level: null,
  };
  /** The list's titles, and its lines in place of chats. */
  function chats(first: boolean, listed: ChatSummary[]) {
    views.chats = listed;
    const { target } = sync({ kind: "connecting" }, first);
    const titles = [...target.querySelectorAll("ul.chats .title")];
    const lines = [...target.querySelectorAll("p.none")];
    return { titles: titles.map(words), lines: lines.map(words) };
  }

  it("lists the chats made here, and says the rest are loading", () => {
    expect(chats(true, [made])).toEqual({
      titles: ["Plan a trip"],
      lines: ["Loading chats…"],
    });
    expect(chats(true, [])).toEqual({
      titles: [],
      lines: ["Loading chats…"],
    });
  });

  it("says an empty list will fill once the sync is over", () => {
    expect(chats(false, [])).toEqual({
      titles: [],
      lines: ["Your chats will show here."],
    });
    expect(chats(false, [made]).lines).toEqual([]);
  });
});
