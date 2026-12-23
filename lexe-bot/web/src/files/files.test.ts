// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { creditsView } from "../test/credits";
import { decodeBase64, download } from "./download";
import {
  badName,
  baseName,
  childPath,
  copyNotice,
  crumbs,
  formatSize,
  isCsv,
  PER_PAGE,
  pageCount,
  pageEntries,
  pagerNumbers,
  parentPath,
  pathWords,
  shownAs,
  unreachable,
  writtenFile,
} from "./files";

afterEach(() => vi.restoreAllMocks());

describe("crumbs", () => {
  it("starts at the home, then each folder down", () => {
    expect(crumbs("Cloud", "")).toEqual([{ label: "Cloud", path: "" }]);
    expect(crumbs("Cloud", "companies/acme")).toEqual([
      { label: "Cloud", path: "" },
      { label: "companies", path: "companies" },
      { label: "acme", path: "companies/acme" },
    ]);
  });

  it("goes through the root for an absolute path", () => {
    expect(crumbs("Cloud", "/etc/ssl/")).toEqual([
      { label: "Cloud", path: "" },
      { label: "/", path: "/" },
      { label: "etc", path: "/etc" },
      { label: "ssl", path: "/etc/ssl" },
    ]);
  });

  it("keeps a computer's shared folder whole", () => {
    expect(crumbs("Laptop", "~/code/src", "~/code")).toEqual([
      { label: "Laptop", path: "" },
      { label: "~/code", path: "~/code" },
      { label: "src", path: "~/code/src" },
    ]);
    expect(crumbs("Laptop", "/Volumes/Work", "/Volumes/Work")).toEqual([
      { label: "Laptop", path: "" },
      { label: "/Volumes/Work", path: "/Volumes/Work" },
    ]);
    // A shared folder that doesn't hold the path, as one a name begins.
    expect(crumbs("Laptop", "~/codex", "~/code")).toEqual([
      { label: "Laptop", path: "" },
      { label: "~", path: "~" },
      { label: "codex", path: "~/codex" },
    ]);
  });
});

describe("pathWords", () => {
  it("says a path as its crumbs do", () => {
    expect(pathWords("Cloud", "")).toBe("Cloud");
    expect(pathWords("Cloud", "notes/ideas 2.md")).toBe(
      "Cloud › notes › ideas 2.md",
    );
    expect(pathWords("Cloud", "/tmp")).toBe("Cloud › / › tmp");
  });
});

describe("paths", () => {
  it("joins a name to its folder", () => {
    expect(childPath("", "a.md")).toBe("a.md");
    expect(childPath("notes", "a.md")).toBe("notes/a.md");
    expect(childPath("/", "etc")).toBe("/etc");
  });

  it("finds a path's last part", () => {
    expect(baseName("notes/a.md")).toBe("a.md");
    expect(baseName("companies/acme/")).toBe("acme");
    expect(baseName("/")).toBe("/");
  });

  it("finds the folder that holds a path", () => {
    expect(parentPath("a.md")).toBe("");
    expect(parentPath("~/notes/summary.md")).toBe("~/notes");
    expect(parentPath("/etc")).toBe("/");
    expect(parentPath("companies/acme/")).toBe("companies");
  });
});

describe("pages", () => {
  it("fills a page with 100 entries, and one page with none", () => {
    expect(PER_PAGE).toBe(100);
    expect(pageCount(0)).toBe(1);
    expect(pageCount(100)).toBe(1);
    expect(pageCount(101)).toBe(2);
    expect(pageCount(1000)).toBe(10);
    expect(pageCount(1001)).toBe(11);
  });

  it("finds the entries on a page", () => {
    const entries = Array.from({ length: 250 }, (_, i) => i + 1);
    expect(pageEntries(entries, 1)).toEqual(entries.slice(0, 100));
    expect(pageEntries(entries, 2)[0]).toBe(101);
    expect(pageEntries(entries, 3)).toEqual(entries.slice(200));
  });
});

describe("pagerNumbers", () => {
  // A run of numbers left out.
  const _ = null;

  it("shows the first, the last, and the page with its neighbours", () => {
    expect(pagerNumbers(1, 13)).toEqual([1, 2, _, 13]);
    expect(pagerNumbers(2, 13)).toEqual([1, 2, 3, _, 13]);
    expect(pagerNumbers(7, 13)).toEqual([1, _, 6, 7, 8, _, 13]);
    expect(pagerNumbers(12, 13)).toEqual([1, _, 11, 12, 13]);
    expect(pagerNumbers(13, 13)).toEqual([1, _, 12, 13]);
  });

  it("shows a number in place of a run of one left out", () => {
    expect(pagerNumbers(3, 13)).toEqual([1, 2, 3, 4, _, 13]);
    expect(pagerNumbers(4, 13)).toEqual([1, 2, 3, 4, 5, _, 13]);
    expect(pagerNumbers(10, 13)).toEqual([1, _, 9, 10, 11, 12, 13]);
  });

  it("shows each of seven pages or fewer", () => {
    expect(pagerNumbers(1, 1)).toEqual([1]);
    expect(pagerNumbers(1, 2)).toEqual([1, 2]);
    expect(pagerNumbers(2, 2)).toEqual([1, 2]);
    expect(pagerNumbers(1, 7)).toEqual([1, 2, 3, 4, 5, 6, 7]);
    expect(pagerNumbers(4, 7)).toEqual([1, 2, 3, 4, 5, 6, 7]);
  });

  it("leaves runs out of eight pages", () => {
    expect(pagerNumbers(1, 8)).toEqual([1, 2, _, 8]);
    expect(pagerNumbers(4, 8)).toEqual([1, 2, 3, 4, 5, _, 8]);
    expect(pagerNumbers(5, 8)).toEqual([1, _, 4, 5, 6, 7, 8]);
    expect(pagerNumbers(8, 8)).toEqual([1, _, 7, 8]);
  });
});

describe("formatSize", () => {
  it("says a size in 1,000s, as the app does", () => {
    expect(formatSize(1)).toBe("1 byte");
    expect(formatSize(999)).toBe("999 bytes");
    expect(formatSize(1500)).toBe("1.5 KB");
    expect(formatSize(2_000_000)).toBe("2.0 MB");
    expect(formatSize(3_481_600)).toBe("3.5 MB");
    expect(formatSize(33_030_140)).toBe("33 MB");
    expect(formatSize(1024 ** 3)).toBe("1.1 GB");
  });
});

describe("unreachable", () => {
  const home = (state: HomeView["state"]) =>
    ({ name: "Cloud", kind: "cloud", state }) as HomeView;

  it("says nothing while the session is open", () => {
    expect(unreachable(home({ kind: "online", computer: "ready" }), null)).toBe(
      null,
    );
  });

  it("says why the files don't show", () => {
    expect(unreachable(home({ kind: "asleep" }), null)).toBe(
      "Cloud is asleep. Wake Cloud to see the files.",
    );
    expect(unreachable(home({ kind: "offline" }), null)).toBe(
      "Cloud is offline. The files show once Cloud is back online.",
    );
    const message = "An account may have at most 32 sockets open at a time";
    const error = { kind: "rate_limited", message } as const;
    expect(unreachable(home({ kind: "unreachable", error }), null)).toBe(
      "An account may have at most 32 sockets open at a time. Trying again.",
    );
  });

  it("offers no wake the credit would refuse", () => {
    const asleep = home({ kind: "asleep" });
    expect(unreachable(asleep, creditsView("lapsed"))).toBe(
      "Cloud is asleep. Out: lapsed.",
    );
    expect(unreachable(asleep, creditsView("used_up"))).toBe(
      "Cloud is asleep. Out: used_up.",
    );
  });
});

describe("copyNotice", () => {
  const home = (state: HomeView["state"]) =>
    ({ name: "Cloud", kind: "cloud", state }) as HomeView;
  // 3:12 PM, seen later that day and the next.
  const at = new Date(2026, 11, 15, 15, 12).getTime();
  const later = new Date(2026, 11, 15, 18).getTime();
  const nextDay = new Date(2026, 11, 16, 9).getTime();

  it("says the home is asleep, and when the copy is from", () => {
    expect(copyNotice(home({ kind: "asleep" }), null, at, later)).toMatch(
      /^Cloud is asleep\. This is your copy from 3:12\sPM\.$/,
    );
    expect(copyNotice(home({ kind: "asleep" }), null, at, nextDay)).toMatch(
      /^Cloud is asleep\. This is your copy from Dec 15, 3:12\sPM\.$/,
    );
  });

  it("says only when the copy is from while the home wakes", () => {
    const waking = home({ kind: "waking", step: "placing" });
    expect(copyNotice(waking, null, at, later)).toMatch(
      /^This is your copy from 3:12\sPM\.$/,
    );
    expect(copyNotice(home({ kind: "connecting" }), null, at, later)).toMatch(
      /^This is your copy from 3:12\sPM\.$/,
    );
  });

  it("says why the credit refuses a wake, then when the copy is from", () => {
    const asleep = home({ kind: "asleep" });
    expect(copyNotice(asleep, creditsView("used_up"), at, later)).toMatch(
      /^Cloud is asleep\. Out: used_up\. This is your copy from 3:12\sPM\.$/,
    );
  });
});

describe("shownAs", () => {
  it("shows pictures, PDFs and pages by their names' endings", () => {
    expect(shownAs("logo.PNG")).toEqual({
      kind: "picture",
      type: "image/png",
    });
    expect(shownAs("map.svg")?.type).toBe("image/svg+xml");
    expect(shownAs("proposal.pdf")).toEqual({
      kind: "pdf",
      type: "application/pdf",
    });
    for (const name of ["deck.html", "Old.HTM"]) {
      expect(shownAs(name)).toEqual({ kind: "page", type: "text/html" });
    }
  });

  it("shows nothing else", () => {
    for (const name of ["notes.md", "png", "a.xhtml", "html", "a.html.txt"]) {
      expect(shownAs(name)).toBeNull();
    }
  });
});

describe("isCsv", () => {
  it("knows a CSV by its name's ending", () => {
    expect(["data.csv", "DATA.CSV"].every(isCsv)).toBe(true);
    expect(["data.csv.md", "csv", "data.tsv"].some(isCsv)).toBe(false);
  });
});

describe("badName", () => {
  it("refuses a slash and the system's names", () => {
    expect(badName("a/b")).toBe("A name can't hold a /.");
    expect(badName(".")).toBe("That name is taken by the system.");
    expect(badName("..")).toBe("That name is taken by the system.");
  });

  it("takes any other name", () => {
    for (const name of ["report.pdf", ".env", "a b", "..."]) {
      expect(badName(name)).toBeNull();
    }
  });
});

describe("writtenFile", () => {
  const input = JSON.stringify({
    path: "companies/acme/brief.md",
    content: "",
  });

  it("finds the file a finished write or edit wrote", () => {
    expect(writtenFile("write", "done", input)).toBe("companies/acme/brief.md");
    expect(writtenFile("edit", "done", input)).toBe("companies/acme/brief.md");
  });

  it("finds none for another tool, or before it's done", () => {
    expect(writtenFile("read", "done", input)).toBe(null);
    expect(writtenFile("write", "running", input)).toBe(null);
    expect(writtenFile("write", "done", "not json")).toBe(null);
  });
});

describe("download", () => {
  it("decodes base64", () => {
    expect(decodeBase64("AAH/")).toEqual(new Uint8Array([0, 1, 255]));
  });

  it("saves the bytes under the file's name, from memory", async () => {
    const blobs: Blob[] = [];
    vi.spyOn(URL, "createObjectURL").mockImplementation((blob) => {
      blobs.push(blob as Blob);
      return "blob:saved";
    });
    vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
    const saved: { name: string; href: string }[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      saved.push({ name: this.download, href: this.href });
    });
    download("logo.png", decodeBase64("AAH/"));
    download("notes.md", "é");
    expect(saved).toEqual([
      { name: "logo.png", href: "blob:saved" },
      { name: "notes.md", href: "blob:saved" },
    ]);
    const bytes = await Promise.all(
      blobs.map(async (blob) => new Uint8Array(await blob.arrayBuffer())),
    );
    expect(bytes).toEqual([
      new Uint8Array([0, 1, 255]),
      new Uint8Array([0xc3, 0xa9]),
    ]);
  });
});
