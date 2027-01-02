// @vitest-environment happy-dom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  botPath,
  chatPath,
  filesPath,
  forgetIncognito,
  guardLeaving,
  navigate,
  parseRoute,
  router,
  shownRoute,
  takeFragment,
  trashPath,
} from "./router.svelte";

describe("parseRoute", () => {
  it("reads each page", () => {
    expect(parseRoute("/")).toEqual({ page: "chat", chat: null });
    expect(parseRoute("/chat/0a1b2c")).toEqual({
      page: "chat",
      chat: "0a1b2c",
    });
    expect(parseRoute("/settings")).toEqual({
      page: "settings",
      section: null,
    });
    expect(parseRoute("/routines")).toEqual({ page: "routines" });
    expect(parseRoute("/bots")).toEqual({ page: "bots" });
    expect(parseRoute("/bot/0a1b2c")).toEqual({ page: "bot", chat: "0a1b2c" });
    expect(parseRoute("/checkout/done")).toEqual({ page: "checkout_done" });
    expect(parseRoute("/connect/nwc/return")).toEqual({
      page: "wallet_return",
    });
    expect(parseRoute("/sign-up")).toEqual({ page: "sign_up" });
    expect(parseRoute("/sign-in")).toEqual({ page: "sign_in" });
    expect(parseRoute("/recover")).toEqual({ page: "recover" });
    expect(parseRoute("/recover/email")).toEqual({ page: "ask_reset" });
    expect(parseRoute("/reset")).toEqual({ page: "reset" });
    expect(parseRoute("/renewal")).toEqual({ page: "renewal" });
    expect(parseRoute("/waitlist")).toEqual({ page: "waitlist" });
    expect(parseRoute("/waitlist/confirm")).toEqual({
      page: "waitlist_confirm",
    });
    expect(parseRoute("/waitlist/leave")).toEqual({ page: "waitlist_leave" });
    expect(parseRoute("/code")).toEqual({ page: "code", app: false });
    expect(parseRoute("/code/app")).toEqual({ page: "code", app: true });
    expect(parseRoute("/add")).toEqual({ page: "add" });
    expect(parseRoute("/debug")).toEqual({ page: "debug" });
  });

  it("reads each section of Settings, and no other", () => {
    for (const section of [
      "account",
      "agent",
      "homes",
      "device",
      "verification",
    ]) {
      const route = { page: "settings", section };
      expect(parseRoute(`/settings/${section}`)).toEqual(route);
      expect(parseRoute(`/settings/${section}/`)).toEqual(route);
    }
    for (const path of ["nope", "Account", "account/email", "account-title"]) {
      expect(parseRoute(`/settings/${path}`)).toEqual({ page: "not_found" });
    }
  });

  it("ignores a trailing slash", () => {
    expect(parseRoute("/settings/")).toEqual({
      page: "settings",
      section: null,
    });
    expect(parseRoute("/chat/ab/")).toEqual({ page: "chat", chat: "ab" });
  });

  it("finds nothing else", () => {
    expect(parseRoute("/chat/")).toEqual({ page: "not_found" });
    expect(parseRoute("/chat/NOT-HEX")).toEqual({ page: "not_found" });
    expect(parseRoute("/chat/ab/more")).toEqual({ page: "not_found" });
    expect(parseRoute("/bot/")).toEqual({ page: "not_found" });
    expect(parseRoute("/bot/NOT-HEX")).toEqual({ page: "not_found" });
    expect(parseRoute("/code/tab")).toEqual({ page: "not_found" });
    expect(parseRoute("/code/app/more")).toEqual({ page: "not_found" });
    expect(parseRoute("/nope")).toEqual({ page: "not_found" });
  });

  it("round-trips a chat's path", () => {
    expect(parseRoute(chatPath("ff00"))).toEqual({
      page: "chat",
      chat: "ff00",
    });
    expect(parseRoute(chatPath(null))).toEqual({ page: "chat", chat: null });
  });

  it("round-trips a bot's path", () => {
    expect(parseRoute(botPath("ff00"))).toEqual({ page: "bot", chat: "ff00" });
  });

  it("puts a block's key in a chat's fragment", () => {
    expect(chatPath("ff00", "ab12-reasoning")).toBe(
      "/chat/ff00#ab12-reasoning",
    );
    expect(chatPath("ff00", "a b")).toBe("/chat/ff00#a%20b");
    expect(chatPath("ff00", null)).toBe("/chat/ff00");
  });

  it("reads a home's files from the path and query", () => {
    expect(parseRoute("/files")).toEqual({
      page: "files",
      home: null,
      path: "",
      file: null,
      pageNumber: 1,
      trash: false,
    });
    expect(parseRoute("/files/ab12/", "?path=notes&file=notes/a.md")).toEqual({
      page: "files",
      home: "ab12",
      path: "notes",
      file: "notes/a.md",
      pageNumber: 1,
      trash: false,
    });
    expect(parseRoute("/files/NOT-HEX")).toEqual({ page: "not_found" });
  });

  /** The route of the path `to`, with its query. */
  const round = (to: string) => {
    const [path, search] = to.split("?");
    return parseRoute(path, search ? `?${search}` : "");
  };

  it("round-trips a folder's and a file's path", () => {
    expect(filesPath(null)).toBe("/files");
    expect(filesPath("ab", "~/a b/c&d")).toBe("/files/ab?path=~/a+b/c%26d");
    expect(round(filesPath("ab", "~/a b/c&d", "~/a b/c&d/e.md"))).toEqual({
      page: "files",
      home: "ab",
      path: "~/a b/c&d",
      file: "~/a b/c&d/e.md",
      pageNumber: 1,
      trash: false,
    });
  });

  it("round-trips the Trash, with the folder it shows in place of", () => {
    expect(trashPath(null)).toBe("/files?trash");
    expect(trashPath("ab", "notes")).toBe("/files/ab?path=notes&trash");
    expect(round(trashPath("ab", "~/a b"))).toEqual({
      page: "files",
      home: "ab",
      path: "~/a b",
      file: null,
      pageNumber: 1,
      trash: true,
    });
    // No file is open over the Trash.
    expect(parseRoute("/files/ab", "?file=a.md&trash")).toMatchObject({
      file: null,
      trash: true,
    });
  });

  it("reads a folder's page, a whole number from 1, else the first", () => {
    const page = (query: string) => {
      const route = parseRoute("/files", query);
      return route.page === "files" && route.pageNumber;
    };
    expect(page("")).toBe(1);
    expect(page("?page=1")).toBe(1);
    expect(page("?path=notes&page=7")).toBe(7);
    for (const wrong of ["0", "-2", "x", "2.5", ""]) {
      expect(page(`?page=${wrong}`)).toBe(1);
    }
  });

  it("round-trips a folder's page, written past the first alone", () => {
    expect(filesPath("ab", "notes", null, 1)).toBe("/files/ab?path=notes");
    expect(filesPath("ab", "notes", null, 3)).toBe(
      "/files/ab?path=notes&page=3",
    );
    expect(round(filesPath("ab", "notes", "notes/a.md", 3))).toEqual({
      page: "files",
      home: "ab",
      path: "notes",
      file: "notes/a.md",
      pageNumber: 3,
      trash: false,
    });
  });

  it("round-trips the page that the Trash's way back goes to", () => {
    expect(trashPath("ab", "notes", 1)).toBe("/files/ab?path=notes&trash");
    expect(trashPath("ab", "notes", 3)).toBe(
      "/files/ab?path=notes&page=3&trash",
    );
    expect(round(trashPath(null, "notes", 3))).toEqual({
      page: "files",
      home: null,
      path: "notes",
      file: null,
      pageNumber: 3,
      trash: true,
    });
  });
});

describe("navigate", () => {
  beforeEach(() => navigate("/", { replace: true }));

  it("adds a history entry", () => {
    const length = history.length;
    navigate("/settings");
    expect(router.path).toBe("/settings");
    expect(location.pathname).toBe("/settings");
    expect(history.length).toBe(length + 1);
  });

  it("replaces the entry when asked, or for the same path", () => {
    const length = history.length;
    navigate("/chat/ab", { replace: true });
    expect(router.path).toBe("/chat/ab");
    navigate("/chat/ab");
    expect(history.length).toBe(length);
  });

  it("keeps the query, and replaces the entry for the same one", () => {
    navigate("/files?path=a");
    expect(router.search).toBe("?path=a");
    const length = history.length;
    navigate("/files?path=b");
    expect(history.length).toBe(length + 1);
    navigate("/files?path=b");
    expect(history.length).toBe(length + 1);
  });

  it("keeps the fragment, and replaces the entry for the same page", () => {
    navigate("/chat/ab");
    const length = history.length;
    navigate(chatPath("ab", "cd"));
    expect(router.hash).toBe("#cd");
    expect(history.length).toBe(length);
    navigate(chatPath("ef", "cd"));
    expect(history.length).toBe(length + 1);
  });

  it("follows the browser's back and forward", () => {
    navigate("/chat/ab");
    // What Back does: the address changes, then `popstate` fires.
    history.replaceState(null, "", "/settings");
    window.dispatchEvent(new PopStateEvent("popstate"));
    expect(router.path).toBe("/settings");
  });
});

describe("a guard on leaving", () => {
  const chat = chatPath("ab");
  beforeEach(() => {
    navigate("/", { replace: true });
    navigate("/settings");
    navigate("/files?path=a", { back: chat });
  });
  afterEach(() => {
    guardLeaving(null);
    document.body.replaceChildren();
  });

  /** Checks that the page is where it was, as opened from the chat. */
  const stayed = () => {
    expect(location.pathname + location.search).toBe("/files?path=a");
    expect(router.path + router.search).toBe("/files?path=a");
    expect(history.state).toEqual({ back: chat });
    expect(router.back).toBe(chat);
  };

  it("asks before Back, which goes only once it may", async () => {
    const ask = vi.fn(async () => false);
    guardLeaving(ask);
    history.back();
    expect(ask).toHaveBeenCalledTimes(1);
    // All that follows from the answer runs before a timer does.
    await new Promise((resolve) => setTimeout(resolve));
    stayed();

    ask.mockResolvedValue(true);
    history.back();
    expect(ask).toHaveBeenCalledTimes(2);
    stayed();
    await vi.waitFor(() => expect(router.path).toBe("/settings"));
    expect(location.pathname).toBe("/settings");
    expect(ask).toHaveBeenCalledTimes(2);
  });

  it.each(["back", "forward"] as const)(
    "has %s close an open dialog, and asks nothing",
    async (way) => {
      navigate("/credits");
      history.back();
      stayed();
      const ask = vi.fn(async () => false);
      guardLeaving(ask);
      const dialog = document.createElement("dialog");
      document.body.append(dialog);
      dialog.showModal();

      history[way]();
      expect(dialog.open).toBe(false);
      expect(ask).not.toHaveBeenCalled();
      stayed();

      // With the dialog closed, a move asks again.
      history.back();
      expect(ask).toHaveBeenCalledTimes(1);
      stayed();
    },
  );
});

describe("an incognito chat's entry", () => {
  const ID = "0a1b2c";
  const chat = { page: "chat", chat: ID };
  const newChat = { page: "chat", chat: null };
  beforeEach(() => {
    navigate("/", { replace: true });
    navigate("/", { incognito: ID });
  });
  afterEach(() => forgetIncognito(ID));

  it("shows the chat, and keeps none of its id", () => {
    expect(shownRoute()).toEqual(chat);
    expect(chatPath(ID)).toBe("/");
    expect(chatPath(ID, "cd")).not.toContain(ID);
    expect(JSON.stringify([location.href, history.state])).not.toMatch(
      /0a1b2c|incognito/i,
    );
  });

  it("is one of its own, beside a new chat's", () => {
    const { length } = history;
    navigate("/", { incognito: ID });
    expect(history.length).toBe(length);
    navigate("/");
    expect(history.length).toBe(length + 1);
    expect(shownRoute()).toEqual(newChat);
    history.back();
    expect(shownRoute()).toEqual(chat);
  });

  it("shows a new chat once the chat ended", () => {
    navigate("/settings");
    forgetIncognito(ID);
    history.back();
    expect(shownRoute()).toEqual(newChat);
  });

  it("shows a new chat after a reload", async () => {
    vi.resetModules();
    const fresh = await import("./router.svelte");
    expect(fresh.shownRoute()).toEqual(newChat);
  });
});

describe("takeFragment", () => {
  beforeEach(() => navigate("/", { replace: true }));

  it("takes the fragment, decoded, off the address once", () => {
    navigate(chatPath("ab", "c d"));
    expect(takeFragment()).toBe("c d");
    expect(router.hash).toBe("");
    expect(location.pathname + location.hash).toBe("/chat/ab");
    expect(takeFragment()).toBe("");
  });
});

describe("where an entry was opened from", () => {
  // An entry that says nothing of where it was opened from.
  beforeEach(() => {
    history.replaceState(null, "", "/");
    navigate("/", { replace: true });
  });

  const chat = chatPath("ab", "cd");
  const file = filesPath("ef", "notes", "notes/a.md");

  it("reads it from an entry pushed with it, and none from one without", () => {
    navigate(file, { back: chat });
    expect(router.back).toBe(chat);
    navigate(filesPath("ef", "notes", "notes/b.md"));
    expect(router.back).toBeNull();
  });

  it("keeps it as the entry's fragment changes, not as a page replaces it", () => {
    navigate(file, { back: chat });
    navigate(`${file}#top`);
    expect(router.back).toBe(chat);
    navigate(file, { replace: true });
    expect(router.back).toBe(chat);
    navigate("/sign-in", { replace: true });
    expect(router.back).toBeNull();
  });

  it("reads none from a state that isn't an in-app path", () => {
    const states = [
      5,
      chat,
      { back: 5 },
      { back: "chat/ab" },
      { back: "//evil.example" },
      { back: "/\\evil.example" },
      { back: "https://evil.example/" },
    ];
    for (const state of states) {
      // What a move through history does: the entry, then `popstate`.
      history.replaceState(state, "", file);
      window.dispatchEvent(new PopStateEvent("popstate"));
      expect(router.back).toBeNull();
    }
  });

  it("reads it again on a move back through history to the entry", () => {
    navigate(file, { back: chat });
    navigate("/settings");
    expect(router.back).toBeNull();
    history.back();
    expect(router.path).toBe("/files/ef");
    expect(router.back).toBe(chat);
  });

  it("reads it on a page load, as a reload keeps it", async () => {
    history.replaceState({ back: chat }, "", file);
    vi.resetModules();
    const { router } = await import("./router.svelte");
    expect(router.back).toBe(chat);
  });
});

it("drops a pasted or reloaded page fragment, even with a history step", async () => {
  for (const state of [null, { page: "old" }]) {
    history.replaceState(state, "", "/chat/ab#page=~/reports/a.html");
    vi.resetModules();
    const fresh = await import("./router.svelte");
    expect(fresh.router.viewer).toBeNull();
    expect(fresh.router.hash).toBe("");
    expect(location.hash).toBe("");
  }
});
