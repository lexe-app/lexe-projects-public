// @vitest-environment happy-dom

import { beforeEach, describe, expect, it } from "vitest";
import {
  chatPath,
  filesPath,
  navigate,
  parseRoute,
  router,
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
    expect(parseRoute("/settings")).toEqual({ page: "settings" });
    expect(parseRoute("/routines")).toEqual({ page: "routines" });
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
    expect(parseRoute("/code")).toEqual({ page: "code" });
    expect(parseRoute("/add")).toEqual({ page: "add" });
  });

  it("ignores a trailing slash", () => {
    expect(parseRoute("/settings/")).toEqual({ page: "settings" });
    expect(parseRoute("/chat/ab/")).toEqual({ page: "chat", chat: "ab" });
  });

  it("finds nothing else", () => {
    expect(parseRoute("/chat/")).toEqual({ page: "not_found" });
    expect(parseRoute("/chat/NOT-HEX")).toEqual({ page: "not_found" });
    expect(parseRoute("/chat/ab/more")).toEqual({ page: "not_found" });
    expect(parseRoute("/nope")).toEqual({ page: "not_found" });
  });

  it("round-trips a chat's path", () => {
    expect(parseRoute(chatPath("ff00"))).toEqual({
      page: "chat",
      chat: "ff00",
    });
    expect(parseRoute(chatPath(null))).toEqual({ page: "chat", chat: null });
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
