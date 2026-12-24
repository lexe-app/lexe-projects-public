// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { when } from "../lib/format";
import { startFake } from "../test/fake";
import { type IconName, PATHS } from "../ui/icons";

// `makeClient` binds the core's sentence for the Trash, so bind it here.
vi.mock("../lib/client", async (actual) => {
  const wasm = await import("../../wasm/lexe_bot_wasm.js");
  return { ...(await actual<object>()), trashNote: wasm.trashNote };
});

const until = (check: () => void, timeout = 10_000) =>
  vi.waitFor(check, { timeout, interval: 10 });
const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();

/** happy-dom's window, which can be set to an address. */
type HappyDom = { happyDOM: { setURL(url: string): void } };
const ORIGIN = location.origin;

let unmountPage = () => {};
let unmountToaster = () => {};
afterEach(() => {
  unmountPage();
  unmountToaster();
  unmountPage = unmountToaster = () => {};
  document.body.replaceChildren();
  vi.restoreAllMocks();
  // The next test's entry says nothing of where it was opened from.
  history.replaceState(null, "");
});

/**
 * The fake in `scenario`, and its Files page, as `show` mounts it for a
 * folder, a file in it, and a home, or where new chats go, or for the
 * home's Trash in the folder's place; or as `open` mounts it at an address,
 * as opened from the in-app path `back` if given, which it follows as the
 * app does; with the app's toaster.
 */
async function start(scenario: FakeScenario) {
  vi.resetModules();
  const { views, dispatch } = await startFake(scenario);
  // The page, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Page = (await import("./FilesPage.svelte")).default;
  const Toaster = (await import("../ui/Toaster.svelte")).default;
  const { navigate, parseRoute, router } = await import("../lib/router.svelte");
  await until(() => expect(views.homes.length).toBeGreaterThan(0));

  const toaster = mount(Toaster, {
    target: document.body.appendChild(document.createElement("div")),
  });
  unmountToaster = () => unmount(toaster);
  const target = document.body.appendChild(document.createElement("div"));
  const show = (
    path = "",
    file: string | null = null,
    home: string | null = null,
    trash = false,
  ) => {
    unmountPage();
    const route = {
      page: "files",
      home,
      path,
      file,
      pageNumber: 1,
      trash,
    } as const;
    const shown = mount(Page, { target, props: { route } });
    unmountPage = () => unmount(shown);
    flushSync();
  };
  const open = (to: string, back?: string) => {
    unmountPage();
    // Back at this origin, from wherever an earlier test's download left
    // the window.
    (window as unknown as HappyDom).happyDOM.setURL(ORIGIN);
    navigate(to, { replace: true });
    // The entry as a link from `back` leaves it, read as a move to it is.
    history.replaceState(back ? { back } : null, "");
    window.dispatchEvent(new PopStateEvent("popstate"));
    const props = {
      get route() {
        const route = parseRoute(router.path, router.search);
        if (route.page !== "files") throw new Error(`Not files: ${to}`);
        return route;
      },
    };
    const shown = mount(Page, { target, props });
    unmountPage = () => unmount(shown);
    flushSync();
  };
  const all = (selector: string) =>
    [...target.querySelectorAll(selector)].map(words);
  const control = (name: string) =>
    [...target.querySelectorAll("button, a")].find((e) => words(e) === name);
  const click = (name: string) => {
    const found = control(name);
    if (!found) throw new Error(`No ${name}: ${words(target)}`);
    (found as HTMLElement).click();
    flushSync();
  };
  const text = () => words(target);
  /** Where the link to the chat in the path's bar goes, if it shows. */
  const barToChat = () =>
    target
      .querySelector('.path-bar a[aria-label="Back to chat"]')
      ?.getAttribute("href");
  /** Chooses `item` from the menu of entry `name`. */
  const choose = (name: string, item: string) => {
    const more = target.querySelector(`[aria-label="More for ${name}"]`);
    if (!more) throw new Error(`No menu for ${name}: ${text()}`);
    (more as HTMLElement).click();
    flushSync();
    click(item);
  };
  /** Writes `value` in the name field labelled `label`, and presses Enter. */
  const name = (label: string, value: string) => {
    const field = target.querySelector<HTMLInputElement>(
      `input[aria-label="${label}"]`,
    );
    if (!field) throw new Error(`No ${label}: ${text()}`);
    field.value = value;
    field.dispatchEvent(
      new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
    );
    flushSync();
  };
  /** The words of each toast showing. */
  const toasted = () =>
    [...document.querySelectorAll(".toast p")].map((p) => words(p));
  /** Presses the button `label` of the toast showing. */
  const pressToast = (label: string) => {
    const buttons = [...document.querySelectorAll(".toast button")];
    const found = buttons.find((b) => words(b) === label);
    if (!found) throw new Error(`No ${label}: ${toasted()}`);
    (found as HTMLElement).click();
    flushSync();
  };
  return {
    views,
    dispatch,
    flushSync,
    target,
    show,
    open,
    all,
    control,
    click,
    text,
    barToChat,
    choose,
    name,
    toasted,
    pressToast,
  };
}

/**
 * The open dialog's button `label`, clicked, once its title is `title`; the
 * words it said under its title.
 */
async function answerDialog(title: string, label: string) {
  await until(() =>
    expect(document.querySelector("dialog h2")?.textContent).toBe(title),
  );
  const body = document.querySelector("dialog p")?.textContent;
  const buttons = [...document.querySelectorAll("dialog button")];
  const found = buttons.find((b) => words(b) === label) as HTMLElement;
  found.click();
  return body;
}

/** A file named `name` of `size` bytes, each `fill`. */
const made = (name: string, size: number, fill = 0x61) =>
  new File([new Uint8Array(size).fill(fill)], name);

/** `event` of `type`, as files dragged or dropped give it. */
function dragged(type: string, files: File[]): DragEvent {
  const event = new Event(type, { bubbles: true, cancelable: true });
  const items = files.map((file) => ({
    kind: "file",
    getAsFile: () => file,
  }));
  const dataTransfer = { types: ["Files"], items, files };
  Object.defineProperty(event, "dataTransfer", { value: dataTransfer });
  return event as DragEvent;
}

const MiB = 1024 * 1024;

describe("the Files page, on the fake", () => {
  // A scenario whose cloud home is awake.
  const awake = "connections_none";

  it("lists a folder, folders first, with sizes", {
    timeout: 30_000,
  }, async () => {
    const { show, all } = await start(awake);
    show();
    await until(() => expect(all(".entries li")).toHaveLength(10));
    const rows = all(".entries li");
    expect(rows.slice(0, 4)).toEqual([
      "archive",
      "companies",
      "notes",
      "private",
    ]);
    expect(rows[4]).toMatch(/^archive\.zip \d+ bytes$/);
    expect(rows[5]).toMatch(/^data\.csv \d+ bytes$/);
    expect(rows.slice(6)).toEqual([
      "heatmap.svg 2.5 MB",
      "logo.png 180 bytes",
      "recording.wav 3.5 MB",
      "server.log 2.4 MB",
    ]);
    expect(all(".crumbs li")).toEqual(["Cloud"]);
  });

  it("hides what a person didn't put there, until asked", {
    timeout: 30_000,
  }, async () => {
    const { show, all, click, control } = await start(awake);
    show();
    await until(() => expect(all(".entries li")).toHaveLength(10));
    expect(all(".entries li")).not.toContain("lost+found");

    click("Show hidden (3)");
    expect(all(".entries li").slice(0, 4)).toEqual([
      ".cache",
      "archive",
      "companies",
      "lost+found",
    ]);
    expect(all(".entries li")).toHaveLength(13);
    expect(control("Hide hidden")).toBeDefined();

    click("Hide hidden");
    expect(all(".entries li")).toHaveLength(10);
    expect(control("Show hidden (3)")).toBeDefined();
  });

  it("shows a folder's path as links up", {
    timeout: 30_000,
  }, async () => {
    const { views, show, all, target } = await start(awake);
    show("companies/acme");
    await until(() => expect(all(".entries li")).toHaveLength(4));
    expect(all(".crumbs li")).toEqual(["Cloud", "companies", "acme"]);
    const nav = target.querySelector("nav.crumbs");
    expect(nav?.getAttribute("aria-label")).toBe("Folder path");
    const home = views.homes.find((h) => h.selected)?.id;
    const links = [...target.querySelectorAll(".crumbs a")];
    expect(links.map((a) => a.getAttribute("href"))).toEqual([
      `/files/${home}`,
      `/files/${home}?path=companies`,
    ]);
    expect(target.querySelector("[aria-current=page]")?.textContent).toBe(
      "acme",
    );
  });

  it("renders markdown as a reply, with Download", {
    timeout: 30_000,
  }, async () => {
    const { show, target, all } = await start(awake);
    show("companies/acme", "companies/acme/brief.md");
    await until(() => expect(target.querySelector(".md table")).not.toBeNull());
    expect(target.querySelector(".md")?.textContent).toContain("Acme Robotics");
    expect(target.querySelector(".sheet")).toBeNull();
    // A paragraph wrapped in the file's source is one, as CommonMark has it.
    const wrapped = [...target.querySelectorAll(".md p")].find((p) =>
      p.textContent?.startsWith("Acme builds"),
    );
    expect(wrapped?.querySelector("br")).toBeNull();
    expect(wrapped?.textContent).toContain("a $40M Series B in March");
    expect(all("button")).toContain("Download");
    expect(all(".crumbs li").at(-1)).toBe("brief.md");
  });

  it("shows other text as it is", { timeout: 30_000 }, async () => {
    const { show, target } = await start(awake);
    show("", ".bash_history");
    await until(() => expect(target.querySelector("pre")).not.toBeNull());
    expect(target.querySelector("pre")?.textContent).toMatch(/^ls\n/);
  });

  it("shows a CSV as a table", { timeout: 30_000 }, async () => {
    const { show, target, all } = await start(awake);
    show("", "data.csv");
    await until(() => expect(target.querySelector("table")).not.toBeNull());
    expect(all("th")).toEqual(["country", "contractors", "currency"]);
    expect(all("tbody tr:first-child td")).toEqual(["Germany", "42", "EUR"]);
    expect(target.querySelector(".sheet table")).not.toBeNull();
    expect(target.querySelector("pre")).toBeNull();
  });

  it("offers a binary file to download, not to read", {
    timeout: 30_000,
  }, async () => {
    const { show, text, all } = await start(awake);
    show("", "archive.zip");
    await until(() => expect(text()).toContain("isn't text"));
    expect(all("button")).toContain("Download");
  });

  it("offers a file too large to show to download", {
    timeout: 30_000,
  }, async () => {
    const { show, text, click, all } = await start(awake);
    show("", "recording.wav");
    await until(() =>
      expect(text()).toContain(
        "This file is 3.5 MB, too large to show here. Download the file, " +
          "then open the downloaded copy.",
      ),
    );
    click("Download");
    await until(() => expect(all("[role=progressbar]")).toHaveLength(1));
  });

  it("says why a folder failed, and tries again", {
    timeout: 30_000,
  }, async () => {
    const { show, all, click } = await start(awake);
    show("private");
    await until(() =>
      expect(all(".callout p")).toEqual([
        "This computer doesn't give lexe.bot permission to open this folder.",
      ]),
    );
    // A steady state, which no alert breaks in to say.
    expect(all("[role=alert]")).toEqual([]);
    click("Try again");
    await until(() => expect(all(".callout p")).toHaveLength(1));
  });

  it("says what can't be opened in its row", {
    timeout: 30_000,
  }, async () => {
    const { show, all, target } = await start(awake);
    show("notes");
    await until(() => expect(all(".entries li")).toHaveLength(9));
    expect(all(".entries li")).toEqual([
      "daily",
      "drafts",
      "locked",
      expect.stringMatching(/^call-notes\.txt \d+ bytes$/),
      expect.stringMatching(/^interview\.txt /),
      "latest Can't be opened here",
      expect.stringMatching(/^requests\.txt /),
      expect.stringMatching(/^summary\.md \d+ bytes$/),
      expect.stringMatching(/^windows\.txt \d+ bytes$/),
    ]);
    const latest = target.querySelectorAll(".entries li")[5];
    expect(latest.querySelector("a, [title]")).toBeNull();
  });

  it("says a folder is empty", { timeout: 30_000 }, async () => {
    const { show, text } = await start(awake);
    show("notes/drafts");
    await until(() => expect(text()).toContain("This folder is empty."));
  });

  it("says a folder holds more than it shows", {
    timeout: 30_000,
  }, async () => {
    const { show, all, text } = await start(awake);
    show("notes/daily");
    await until(() => expect(all(".entries li")).toHaveLength(2));
    expect(text()).toContain("This folder holds more files than shown here.");
  });

  it("focuses where Back and Forward went", {
    timeout: 30_000,
  }, async () => {
    const { show, all, target } = await start(awake);
    show("companies/acme");
    await until(() => expect(all(".entries li")).toHaveLength(4));
    expect(document.activeElement).toBe(document.body);
    window.dispatchEvent(new PopStateEvent("popstate"));
    const here = target.querySelector("[aria-current=page]");
    await until(() => expect(document.activeElement).toBe(here));
  });

  it("keeps the path at the top of a long file, with the way back up", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    page.show("companies/acme", "companies/acme/brief.md");
    await until(() => expect(page.control("Download")).toBeTruthy());
    const scroller = page.target.querySelector<HTMLElement>(".files")!;
    const bar = page.target.querySelector(".path-bar")!;
    /** Scrolls the page to `top`. */
    const scroll = (top: number) => {
      scroller.scrollTop = top;
      scroller.dispatchEvent(new Event("scroll"));
    };
    expect(bar.classList).not.toContain("scrolled");
    scroll(500);
    await until(() => expect(bar.classList).toContain("scrolled"));

    page.click("Back to top");
    await until(() => expect(scroller.scrollTop).toBe(0));
    expect(words(document.activeElement!)).toBe("brief.md");
    scroll(0);
    await until(() => expect(bar.classList).not.toContain("scrolled"));
  });

  it("offers the way back to the chat a file was opened from", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    const home = page.views.homes.find((h) => h.selected)!.id;
    const brief = `/files/${home}?path=companies/acme&file=companies/acme/brief.md`;
    const chat = "/chat/ab12#cd34";
    page.open(brief, chat);
    // In the path's bar, there as the file loads, and once it shows.
    expect(page.control("Download")).toBeUndefined();
    expect(page.barToChat()).toBe(chat);
    await until(() => expect(page.control("Download")).toBeTruthy());
    expect(page.barToChat()).toBe(chat);
    // Under the file too, beside the way up.
    expect(page.all(".back")).toEqual(["Back to chat", "Back to acme"]);
    const under = page.target.querySelector(".ways-back .back");
    expect(under?.getAttribute("href")).toBe(chat);

    // Opened otherwise, the file offers the way up alone.
    page.open(brief);
    await until(() => expect(page.control("Download")).toBeTruthy());
    expect(page.barToChat()).toBeUndefined();
    expect(page.all(".back")).toEqual(["Back to acme"]);
  });

  it("goes back to the chat by the link in the path's bar", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    const home = page.views.homes.find((h) => h.selected)!.id;
    page.open(`/files/${home}?path=companies`, "/chat/ab12#cd34");
    const link = page.target.querySelector<HTMLElement>(".path-bar .to-chat")!;
    expect(words(link)).toBe("Chat");
    expect(link.title).toBe("Back to chat");
    const { router } = await import("../lib/router.svelte");
    link.click();
    // As the app does once the address leaves Files.
    unmountPage();
    unmountPage = () => {};
    expect(router.path + router.hash).toBe("/chat/ab12#cd34");
  });

  it("leaves the way back to the chat behind once the file is closed", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    const home = page.views.homes.find((h) => h.selected)!.id;
    const brief = `/files/${home}?path=companies/acme&file=companies/acme/brief.md`;
    page.open(brief, "/chat/ab12#cd34");
    expect(page.barToChat()).toBe("/chat/ab12#cd34");

    page.click("Back to acme");
    await until(() => expect(page.all(".entries li")).toHaveLength(4));
    const row = page.all(".entries a").find((e) => e?.startsWith("brief.md"));
    expect(page.barToChat()).toBeUndefined();
    page.click(row!);
    await until(() => expect(page.control("Download")).toBeTruthy());
    expect(page.barToChat()).toBeUndefined();
    expect(page.all(".back")).toEqual(["Back to acme"]);
  });

  it("offers the way back to the chat a folder was opened from", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    const home = page.views.homes.find((h) => h.selected)!.id;
    const acme = `/files/${home}?path=companies/acme`;
    const chat = "/chat/ab12#cd34";
    page.open(acme, chat);
    // In the path's bar alone, there as the folder loads, and once it lists.
    expect(page.all(".loading")).toEqual(["Loading"]);
    expect(page.barToChat()).toBe(chat);
    await until(() => expect(page.all(".entries li")).toHaveLength(4));
    expect(page.barToChat()).toBe(chat);
    expect(page.all(".back")).toEqual([]);

    // Left behind once the user moves within Files.
    page.click("companies");
    await until(() => expect(page.barToChat()).toBeUndefined());

    // Opened otherwise, the folder offers none.
    page.open(acme);
    await until(() => expect(page.all(".entries li")).toHaveLength(4));
    expect(page.barToChat()).toBeUndefined();
  });

  it("offers the way back to the chat from a folder that failed", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    const home = page.views.homes.find((h) => h.selected)!.id;
    page.open(`/files/${home}?path=private`, "/chat/ab12#cd34");
    await until(() => expect(page.all(".callout.bad")).toHaveLength(1));
    expect(page.barToChat()).toBe("/chat/ab12#cd34");
    expect(page.all(".back")).toEqual([]);
  });

  it("offers the way back to the chat while a home is out of reach", {
    timeout: 30_000,
  }, async () => {
    const page = await start("signed_in");
    const chat = "/chat/ab12#cd34";
    const cloud = page.views.homes.find((h) => h.selected)!;
    const laptop = page.views.homes.find((h) => h.name === "Work laptop")!;
    // Asleep, then not paired; a folder, then a file.
    for (const { id } of [cloud, laptop]) {
      for (const search of ["path=notes", "path=notes&file=notes/summary.md"]) {
        page.open(`/files/${id}?${search}`, chat);
        await until(() => expect(page.all("[role=note]")).toHaveLength(1));
        expect(page.barToChat()).toBe(chat);
      }
    }
  });

  it("links a home not there to where new chats go", {
    timeout: 30_000,
  }, async () => {
    const { show, text, control } = await start(awake);
    show("", null, "no-such-home");
    expect(text()).toContain("There's no such home.");
    expect(control("See Cloud's files")?.getAttribute("href")).toBe("/files");
  });

  it("offers a home asleep its wake, then lists", {
    timeout: 60_000,
  }, async () => {
    const { show, all, click, control } = await start("signed_in");
    show();
    await until(() =>
      expect(all("[role=note] p")).toEqual([
        "Cloud is asleep. Wake Cloud to see the files.",
      ]),
    );
    expect(all(".entries li")).toEqual([]);
    // Offered once the credit is read.
    await until(() => expect(control("Wake now")).toBeDefined());
    click("Wake now");
    await until(() => expect(all(".entries li")).toHaveLength(10), 40_000);
  });

  it("offers a home not paired its pairing", {
    timeout: 30_000,
  }, async () => {
    const { views, show, all, click, control, target } =
      await start("signed_in");
    const laptop = views.homes.find((h) => h.name === "Work laptop")!;
    show("", null, laptop.id);
    expect(all("[role=note] p")).toEqual([
      "Pair this device with Work laptop to see the files.",
    ]);
    click("Pair this device");
    const field = target.querySelector("input");
    await until(() => expect(document.activeElement).toBe(field));
    expect(all("label")).toEqual(["Pairing code for Work laptop"]);
    expect(all(".pair .hint")).toEqual([
      "Run lexebot pair on that computer to see its code. The code works " +
        "for 5 minutes.",
    ]);
    expect(control("Pair this device")).toBeUndefined();
  });

  it("shows a picture in place", { timeout: 30_000 }, async () => {
    const { show, target } = await start(awake);
    show("", "logo.png");
    await until(() =>
      expect(target.querySelector("img")?.getAttribute("alt")).toBe("logo.png"),
    );
    expect(target.querySelector("img")?.getAttribute("src")).toMatch(/^blob:/);
  });

  it("reads a large picture by ranges to show it, once", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, show, target, text } = await start(awake);
    show("", "heatmap.svg");
    await until(() => expect(text()).toMatch(/Loading [\d.]+ MB of 2\.5 MB/));
    const src = () => target.querySelector("img")?.getAttribute("src");
    await until(() => expect(src()).toMatch(/^blob:/));

    // The home's view, updated, brings the same file: read once only.
    const shown = src();
    const home = views.homes.find((h) => h.selected)!;
    const before = home.files;
    dispatch({ kind: "list_files", home: home.id, path: "" });
    await until(() =>
      expect(views.homes.find((h) => h.selected)?.files).not.toBe(before),
    );
    expect(text()).not.toContain("Loading");
    expect(src()).toBe(shown);
  });

  it("offers a PDF to open in a new tab, or download", {
    timeout: 30_000,
  }, async () => {
    const { show, control, all } = await start(awake);
    show("companies/acme", "companies/acme/proposal.pdf");
    await until(() => expect(control("Open PDF")).toBeDefined());
    const open = control("Open PDF");
    expect(open?.getAttribute("href")).toMatch(/^blob:/);
    expect(open?.getAttribute("target")).toBe("_blank");
    expect(all("button")).toContain("Download");
  });

  it("uploads files chosen, one after another, then lists them", {
    timeout: 30_000,
  }, async () => {
    const { show, all, target, click } = await start(awake);
    show("notes");
    await until(() => expect(all(".entries li")).toHaveLength(9));
    click("Upload");
    const input = target.querySelector<HTMLInputElement>("input[type=file]")!;
    const chosen = [made("big.bin", 2.5 * MiB), made("small.txt", 5)];
    Object.defineProperty(input, "files", { value: chosen });
    input.dispatchEvent(new Event("change", { bubbles: true }));

    // The first moves while the second waits.
    await until(() =>
      expect(
        target.querySelector("[role=progressbar]")?.getAttribute("aria-label"),
      ).toBe("Uploading big.bin"),
    );
    expect(all(".transfer")).toContainEqual("small.txt Waiting Cancel");
    await until(() =>
      expect(all(".entries li")).toEqual([
        "daily",
        "drafts",
        "locked",
        "big.bin 2.6 MB",
        expect.stringMatching(/^call-notes\.txt/),
        expect.stringMatching(/^interview\.txt/),
        "latest Can't be opened here",
        expect.stringMatching(/^requests\.txt/),
        "small.txt 5 bytes",
        expect.stringMatching(/^summary\.md/),
        expect.stringMatching(/^windows\.txt/),
      ]),
    );
    expect(all(".transfer")).toEqual([]);
  });

  it("uploads files dropped on the folder", {
    timeout: 30_000,
  }, async () => {
    const { show, all, target } = await start(awake);
    show("notes/drafts");
    await until(() =>
      expect(target.textContent).toContain("This folder is empty."),
    );
    const folder = target.querySelector(".folder")!;
    folder.dispatchEvent(dragged("dragover", []));
    await until(() => expect(folder.classList).toContain("dragging"));
    folder.dispatchEvent(dragged("drop", [made("plan.md", 12)]));
    await until(() => expect(all(".entries li")).toEqual(["plan.md 12 bytes"]));
    expect(folder.classList).not.toContain("dragging");
  });

  it("asks before replacing a file", { timeout: 30_000 }, async () => {
    const { show, all, target, click, control } = await start(awake);
    show();
    await until(() => expect(all(".entries li")).toHaveLength(10));
    const input = target.querySelector<HTMLInputElement>("input[type=file]")!;
    Object.defineProperty(input, "files", {
      value: [made("data.csv", 3), made("logo.png", 4)],
    });
    input.dispatchEvent(new Event("change", { bubbles: true }));
    await until(() =>
      expect(all(".transfer")).toEqual([
        "data.csv Replace data.csv? Replace Skip",
        "logo.png Replace logo.png? Replace Skip",
      ]),
    );
    expect(all("[role=progressbar]")).toEqual([]);

    // Skips one; replaces the other.
    const rows = [...target.querySelectorAll(".transfer")];
    (rows[1].querySelector("button.ghost") as HTMLElement).click();
    expect(control("Replace")).toBeDefined();
    click("Replace");
    await until(() => expect(all(".entries li")).toContain("data.csv 3 bytes"));
    expect(all(".entries li")).toContain("logo.png 180 bytes");
    expect(all(".transfer")).toEqual([]);
  });

  it("makes a folder, its name asked in place", {
    timeout: 30_000,
  }, async () => {
    const { show, all, click, name } = await start(awake);
    show("notes");
    await until(() => expect(all(".entries li")).toHaveLength(9));
    click("New folder");
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "New folder's name",
    );
    name("New folder's name", "ideas");
    await until(() =>
      expect(all(".entries li").slice(0, 3)).toEqual([
        "daily",
        "drafts",
        "ideas",
      ]),
    );
  });

  it("says why a name can't be", { timeout: 30_000 }, async () => {
    const { show, all, click, name } = await start(awake);
    show("notes");
    await until(() => expect(all(".entries li")).toHaveLength(9));
    click("New folder");
    name("New folder's name", "a/b");
    expect(all("[role=alert]")).toEqual(["A name can't hold a /. Dismiss"]);
    click("Dismiss");
    expect(all("[role=alert]")).toEqual([]);
  });

  it("renames an entry in place", { timeout: 30_000 }, async () => {
    const { show, all, choose, name, target } = await start(awake);
    show();
    await until(() => expect(all(".entries li")).toHaveLength(10));
    choose("data.csv", "Rename");
    const field = target.querySelector<HTMLInputElement>(
      'input[aria-label="New name for data.csv"]',
    );
    expect(document.activeElement).toBe(field);
    expect(field?.value).toBe("data.csv");
    name("New name for data.csv", "figures.csv");
    await until(() =>
      expect(all(".entries li")).toContainEqual(
        expect.stringMatching(/^figures\.csv \d+ bytes$/),
      ),
    );
    expect(all(".entries li").join()).not.toContain("data.csv");
  });

  it("says why a rename was refused", { timeout: 30_000 }, async () => {
    const { show, all, choose, name } = await start(awake);
    show();
    await until(() => expect(all(".entries li")).toHaveLength(10));
    choose("data.csv", "Rename");
    name("New name for data.csv", "logo.png");
    await until(() => expect(all("[role=alert]")).toHaveLength(1));
    expect(all(".entries li")).toHaveLength(10);
  });

  it("deletes a file for good once confirmed, where there's no Trash", {
    timeout: 30_000,
  }, async () => {
    const { views, show, all, choose } = await start("sandbox_in_force");
    const laptop = views.homes.find((h) => h.name === "Work laptop")!;
    show("~/lexebot", null, laptop.id);
    await until(() => expect(all(".entries li")).toHaveLength(2));
    choose("todo.md", "Delete");
    expect(await answerDialog("Delete todo.md?", "Delete")).toBe(
      "Deleting can't be undone.",
    );
    await until(() => expect(all(".entries li")).toEqual(["notes"]));
  });

  it("deletes a folder and what it holds once confirmed, where there's no Trash", {
    timeout: 30_000,
  }, async () => {
    const { views, show, all, choose } = await start("sandbox_in_force");
    const laptop = views.homes.find((h) => h.name === "Work laptop")!;
    show("~/lexebot", null, laptop.id);
    await until(() => expect(all(".entries li")).toHaveLength(2));
    choose("notes", "Delete");
    await answerDialog("Delete notes and everything in it?", "Cancel");
    choose("notes", "Delete");
    await answerDialog("Delete notes and everything in it?", "Delete");
    await until(() =>
      expect(all(".entries li")).toEqual([expect.stringMatching(/^todo\.md/)]),
    );
  });

  it("downloads a file by ranges, with progress", {
    timeout: 30_000,
  }, async () => {
    const { show, all, choose, target } = await start(awake);
    const saved: string[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      saved.push(this.download);
    });
    show();
    await until(() => expect(all(".entries li")).toHaveLength(10));
    choose("recording.wav", "Download");
    const bar = () => target.querySelector("[role=progressbar]");
    await until(() =>
      expect(Number(bar()?.getAttribute("aria-valuenow"))).toBeGreaterThan(0),
    );
    expect(bar()?.getAttribute("aria-label")).toBe("Downloading recording.wav");
    expect(bar()?.getAttribute("aria-valuemax")).toBe("3481600");
    await until(() => expect(saved).toEqual(["recording.wav"]));
    expect(all(".transfer")).toEqual([]);
  });

  it("cancels a download", { timeout: 30_000 }, async () => {
    const { show, all, choose, click, target } = await start(awake);
    const saved = vi.spyOn(HTMLAnchorElement.prototype, "click");
    show();
    await until(() => expect(all(".entries li")).toHaveLength(10));
    choose("recording.wav", "Download");
    await until(() =>
      expect(target.querySelector("[role=progressbar]")).not.toBeNull(),
    );
    click("Cancel");
    expect(all(".transfer")).toEqual([expect.stringContaining("Cancelling")]);
    await until(() => expect(all(".transfer")).toEqual([]));
    expect(saved).not.toHaveBeenCalled();
  });

  it("says a file changed while it was downloading", {
    timeout: 30_000,
  }, async () => {
    const { show, all, choose, click } = await start(awake);
    show();
    await until(() => expect(all(".entries li")).toHaveLength(10));
    choose("server.log", "Download");
    await until(() =>
      expect(all(".transfer [role=alert]")).toEqual([
        "server.log changed while it was downloading.",
      ]),
    );
    click("Dismiss");
    expect(all(".transfer")).toEqual([]);
  });

  it("shows a computer's shared folders, changed only where it may", {
    timeout: 30_000,
  }, async () => {
    // A scenario whose machine home is paired.
    const { views, show, all, control, target, text } =
      await start("sandbox_in_force");
    const laptop = views.homes.find((h) => h.name === "Work laptop")!;
    const words =
      "Work laptop shares these folders with the agent. To share another " +
      "folder, run this command on Work laptop: lexebot folders add <folder>";
    const changes = () =>
      ["Upload", "New folder"].filter((name) => control(name));
    const calls = () =>
      views.homes.find((h) => h.id === laptop.id)?.files.changes_files;
    await until(() => expect(calls()).toBe(true));

    show("", null, laptop.id);
    await until(() =>
      expect(all(".entries li")).toEqual(["~/lexebot", "~/Documents"]),
    );
    expect(all(".crumbs li")).toEqual(["Work laptop"]);
    expect(text()).toContain(words);
    expect(changes()).toEqual([]);
    expect(target.querySelector("[aria-label^='More for']")).toBeNull();

    show("~/Documents/acme", null, laptop.id);
    await until(() => expect(all(".entries li")).toHaveLength(1));
    expect(all(".crumbs li")).toEqual(["Work laptop", "~/Documents", "acme"]);
    expect(text()).not.toContain(words);
    expect(changes()).toEqual([]);
    const more = target.querySelector("[aria-label='More for brief.md']");
    (more as HTMLElement).click();
    await until(() => expect(all("[role=menuitem]")).toEqual(["Download"]));

    show("~/lexebot", null, laptop.id);
    await until(() => expect(all(".entries li")).toHaveLength(2));
    expect(all(".crumbs li")).toEqual(["Work laptop", "~/lexebot"]);
    expect(changes()).toEqual(["Upload", "New folder"]);
  });

  it("offers no change while the computer is asleep", {
    timeout: 30_000,
  }, async () => {
    const { show, all, control, target } = await start("signed_in");
    show();
    await until(() => expect(all("[role=note] p")).toHaveLength(1));
    for (const name of ["Upload", "New folder"]) {
      expect(control(name)).toBeUndefined();
    }
    expect(target.querySelector("input[type=file]")).toBeNull();
    expect(target.querySelector("[aria-label^='More for']")).toBeNull();
  });
});

describe("the Files page from this device's copies, on the fake", () => {
  const fromCopy = /^This is your copy from .+\.$/;
  const asleepCopy = /^Cloud is asleep\. This is your copy from .+\.$/;

  it("shows a folder from its copy while its home sleeps, greying the rest", {
    timeout: 30_000,
  }, async () => {
    const { show, all, control, target } = await start("files_asleep");
    show();
    await until(() => expect(all(".entries li")).toHaveLength(10));
    expect(all("[role=note] p")).toEqual([expect.stringMatching(asleepCopy)]);
    await until(() => expect(control("Wake now")).toBeDefined());

    const links = [...target.querySelectorAll("a.entry")].map(words);
    expect(links).toEqual(["companies", "notes", "heatmap.svg 2.5 MB"]);
    const greyed = [...target.querySelectorAll<HTMLElement>(".entry.unkept")];
    expect(greyed.map((entry) => entry.dataset.entry)).toEqual([
      "archive",
      "private",
      "archive.zip",
      "data.csv",
      "logo.png",
      "recording.wav",
      "server.log",
    ]);
    for (const entry of greyed) {
      expect(entry.title).toBe("Wake Cloud to open the file.");
      expect(words(entry)).toMatch(/ Wake Cloud to open the file\.$/);
      expect(entry.closest("a, [tabindex]")).toBeNull();
    }
  });

  it("offers the way back to the chat over a copy", {
    timeout: 30_000,
  }, async () => {
    const page = await start("files_asleep");
    const chat = "/chat/ab12#cd34";
    const home = page.views.homes.find((h) => h.selected)!.id;
    page.open(`/files/${home}?path=notes`, chat);
    await until(() => expect(page.all(".entries li")).not.toEqual([]));
    expect(page.all("[role=note] p")).toEqual([
      expect.stringMatching(asleepCopy),
    ]);
    expect(page.barToChat()).toBe(chat);

    page.open(`/files/${home}?path=notes&file=notes/summary.md`, chat);
    await until(() => expect(page.text()).toContain("Ideas: a reading list"));
    expect(page.barToChat()).toBe(chat);
    expect(page.all(".back")).toEqual(["Back to chat", "Back to notes"]);
  });

  it("opens a file from its copy while its home sleeps, then the home's", {
    timeout: 60_000,
  }, async () => {
    const { show, all, click, control, text } = await start("files_asleep");
    show("notes", "notes/summary.md");
    await until(() => expect(text()).toContain("Ideas: a reading list"));
    expect(all("[role=note] p")).toEqual([expect.stringMatching(asleepCopy)]);
    await until(() => expect(control("Wake now")).toBeDefined());

    // While it wakes, the copy says only when it is from.
    click("Wake now");
    await until(() =>
      expect(all("[role=note] p")).toEqual([expect.stringMatching(fromCopy)]),
    );
    expect(control("Wake now")).toBeUndefined();
    await until(() => expect(all("[role=note] p")).toEqual([]), 40_000);
    expect(text()).toContain("Ideas: a reading list");
  });

  it("shows a large picture from its copy while its home sleeps", {
    timeout: 30_000,
  }, async () => {
    const { show, target } = await start("files_asleep");
    show("", "heatmap.svg");
    await until(() =>
      expect(target.querySelector("img")?.getAttribute("src")).toMatch(
        /^blob:/,
      ),
    );
  });

  it("says a home asleep must wake for a file it has no copy of", {
    timeout: 30_000,
  }, async () => {
    const { show, all } = await start("files_asleep");
    show("", "data.csv");
    await until(() =>
      expect(all("[role=note] p")).toEqual([
        "Cloud is asleep. Wake Cloud to see the files.",
      ]),
    );
  });

  it("says that an open file changed, and shows the new version once asked", {
    timeout: 30_000,
  }, async () => {
    const { show, all, click, text } = await start("files_change");
    show("notes", "notes/summary.md");
    await until(() => expect(text()).toContain("Ideas: a reading list"));
    await until(
      () => expect(all(".callout p")).toEqual(["This file has changed."]),
      20_000,
    );
    expect(all(".callout.warn")).toEqual([]);
    expect(text()).not.toContain("Added after you opened this file.");
    click("Show new version");
    await until(() =>
      expect(text()).toContain("Added after you opened this file."),
    );
    expect(all(".callout p")).toEqual([]);
  });

  it("says that an open file is no longer there, and keeps it on screen", {
    timeout: 30_000,
  }, async () => {
    const { show, all, control, text } = await start("files_change");
    show("", "data.csv");
    await until(() => expect(text()).toContain("Germany"));
    await until(
      () =>
        expect(all(".callout.warn p")).toEqual([
          "This file is no longer there.",
        ]),
      20_000,
    );
    expect(control("Show new version")).toBeUndefined();
    expect(text()).toContain("Germany");
  });
});

describe("the Trash, on the fake", () => {
  // A scenario whose cloud home is awake, its Trash holding `ideas.md` from
  // `notes`, then `drafts-2025` from the home folder.
  const awake = "connections_none";

  /** The Files page on the cloud home's Trash, once it lists. */
  async function trashPage() {
    const page = await start(awake);
    page.show("", null, null, true);
    await until(() => expect(page.all(".entries li")).toHaveLength(2));
    return page;
  }

  it("moves an entry to the Trash without asking, and Undo puts it back", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    page.show();
    await until(() => expect(page.all(".entries li")).toHaveLength(10));

    page.choose("logo.png", "Delete");
    await until(() => expect(page.all(".entries li")).toHaveLength(9));
    expect(document.querySelector("dialog")).toBeNull();
    expect(page.all(".entries li").join()).not.toContain("logo.png");
    expect(page.toasted()).toEqual(["Moved logo.png to the Trash"]);

    page.pressToast("Undo");
    expect(page.toasted()).toEqual([]);
    await until(() =>
      expect(page.all(".entries li")).toContain("logo.png 180 bytes"),
    );
    expect(page.all(".entries li")).toHaveLength(10);
  });

  it("says why Undo failed, the entry gone from the Trash", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    const home = page.views.homes.find((h) => h.selected)!.id;
    page.show();
    await until(() => expect(page.all(".entries li")).toHaveLength(10));
    page.choose("logo.png", "Delete");
    await until(() =>
      expect(page.toasted()).toEqual(["Moved logo.png to the Trash"]),
    );

    const { connected } = await import("../lib/views.svelte");
    await (await connected()).emptyTrash(home);
    page.pressToast("Undo");
    await until(() =>
      expect(page.toasted()).toEqual([
        "This file or folder isn't in the Trash.",
      ]),
    );
    expect(page.all(".entries li")).toHaveLength(9);
    expect(page.all(".entries li").join()).not.toContain("logo.png");
  });

  it("says why a delete failed, then lists the folder again", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    const home = page.views.homes.find((h) => h.selected)!.id;
    page.show();
    await until(() => expect(page.all(".entries li")).toHaveLength(10));
    // Gone from the computer, as the listing doesn't yet know.
    const { connected } = await import("../lib/views.svelte");
    await (await connected()).removeFile(home, "logo.png", false);
    expect(page.all(".entries li")).toContain("logo.png 180 bytes");

    page.choose("logo.png", "Delete");
    await until(() =>
      expect(page.all("[role=alert]")).toEqual([
        "This file or folder doesn't exist. Dismiss",
      ]),
    );
    expect(page.toasted()).toEqual([]);
    await until(() => expect(page.all(".entries li")).toHaveLength(9));
    expect(page.all(".entries li").join()).not.toContain("logo.png");
  });

  it("offers the Trash while a folder shows, but not a file", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    page.show("notes");
    await until(() => expect(page.all(".entries li")).toHaveLength(9));
    expect(page.control("Trash")).toBeDefined();
    page.show("", "data.csv");
    await until(() =>
      expect(page.target.querySelector("table")).not.toBeNull(),
    );
    expect(page.control("Trash")).toBeUndefined();
    // Nor over the Trash itself.
    page.show("", null, null, true);
    await until(() => expect(page.all(".entries li")).toHaveLength(2));
    expect(page.control("Trash")).toBeUndefined();
  });

  it("offers no Trash on a computer, which has none", {
    timeout: 30_000,
  }, async () => {
    const { views, show, all, control } = await start("sandbox_in_force");
    const laptop = views.homes.find((h) => h.name === "Work laptop")!;
    show("~/lexebot", null, laptop.id);
    await until(() => expect(all(".entries li")).toHaveLength(2));
    expect(control("New folder")).toBeDefined();
    expect(control("Trash")).toBeUndefined();
  });

  it("offers no Trash while its home is out of reach", {
    timeout: 30_000,
  }, async () => {
    const { views, flushSync, show, all, control } = await start(awake);
    show();
    await until(() => expect(control("Trash")).toBeDefined());
    // Gone to sleep, as the core shows it, its last status kept.
    views.homes = views.homes.map((h) =>
      h.selected ? { ...h, state: { kind: "asleep" } } : h,
    );
    flushSync();
    expect(all("[role=note] p")).toEqual([
      expect.stringMatching(/^Cloud is asleep\./),
    ]);
    expect(views.homes.find((h) => h.selected)?.files.has_trash).toBe(true);
    expect(control("Trash")).toBeUndefined();
  });

  it("opens in the folder's place, with the way back to it", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    const home = page.views.homes.find((h) => h.selected)!.id;
    page.show("notes");
    await until(() => expect(page.all(".entries li")).toHaveLength(9));
    // Where the router goes, whatever page an earlier test left the window
    // on.
    const went: unknown[] = [];
    for (const method of ["pushState", "replaceState"] as const) {
      vi.spyOn(history, method).mockImplementation((_, __, to) => {
        went.push(to);
      });
    }
    page.click("Trash");
    expect(went).toEqual([`/files/${home}?path=notes&trash`]);

    page.show("notes", null, home, true);
    await until(() => expect(page.all(".entries li")).toHaveLength(2));
    expect(page.all(".crumbs li")).toEqual(["Cloud", "Trash"]);
    expect(page.control("Back to notes")?.getAttribute("href")).toBe(
      `/files/${home}?path=notes`,
    );
  });

  it("lists each entry's name, where it was, and when it was deleted", {
    timeout: 30_000,
  }, async () => {
    const { views, all, text, target, control } = await trashPage();
    expect(all("h2")).toEqual(["Trash"]);
    expect(text()).toContain(
      "Trash Files and folders in the Trash are " +
        "deleted for good after 30 days.",
    );
    const trash = views.homes.find((h) => h.selected)?.files.trash;
    if (trash?.kind !== "listed") throw new Error(`Not listed: ${trash}`);
    const [ideas, drafts] = trash.entries;
    expect(all(".entries li")).toEqual([
      // The dot between where and when is drawn, not written.
      `ideas.md From Cloud › notes Deleted ${when(ideas.deleted_at)}`,
      `drafts-2025 From Cloud Deleted ${when(drafts.deleted_at)}`,
    ]);
    // A file's icon, then a folder's; neither opens.
    const drawn = (name: IconName) => {
      const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      svg.innerHTML = PATHS[name];
      return svg.innerHTML;
    };
    const icons = [...target.querySelectorAll(".entries li .entry svg")];
    expect(icons.map((icon) => icon.innerHTML)).toEqual([
      drawn("file"),
      drawn("folder"),
    ]);
    expect(target.querySelector(".entries a")).toBeNull();
    expect(control("Empty Trash")).toBeDefined();
  });

  it("puts an entry back, and says where, renamed if its name is taken", {
    timeout: 30_000,
  }, async () => {
    const page = await start(awake);
    const home = page.views.homes.find((h) => h.selected)!;
    await until(() => expect(home.files.has_trash).toBe(true));
    const { connected } = await import("../lib/views.svelte");
    await (await connected()).makeFolder(home.id, "drafts-2025");
    page.show("", null, null, true);
    await until(() => expect(page.all(".entries li")).toHaveLength(2));

    page.choose("ideas.md", "Put back");
    await until(() =>
      expect(page.all(".entries li")).toEqual([
        expect.stringMatching(/^drafts-2025 /),
      ]),
    );
    expect(page.toasted()).toEqual(["Put back as Cloud › notes › ideas.md"]);

    page.choose("drafts-2025", "Put back");
    await until(() => expect(page.text()).toContain("The Trash is empty."));
    expect(page.toasted()).toContain("Put back as Cloud › drafts-2025 2");
    expect(page.control("Empty Trash")).toBeUndefined();
  });

  it("asks before deleting an entry for good", {
    timeout: 30_000,
  }, async () => {
    const page = await trashPage();
    const client = await (await import("../lib/views.svelte")).connected();
    const deleted = vi.spyOn(client, "deleteTrash");

    page.choose("ideas.md", "Delete for good");
    expect(await answerDialog("Delete ideas.md for good?", "Cancel")).toBe(
      "Deleting can't be undone.",
    );
    await until(() => expect(document.querySelector("dialog")).toBeNull());
    await new Promise((resolve) => setTimeout(resolve));
    expect(deleted).not.toHaveBeenCalled();

    page.choose("ideas.md", "Delete for good");
    await answerDialog("Delete ideas.md for good?", "Delete");
    await until(() => expect(page.all(".entries li")).toHaveLength(1));
    expect(deleted).toHaveBeenCalledWith(expect.any(String), "ideas.md");
    expect(page.all(".entries li")[0]).toMatch(/^drafts-2025 /);
  });

  it("asks before emptying, then says it's empty", {
    timeout: 30_000,
  }, async () => {
    const page = await trashPage();
    const client = await (await import("../lib/views.svelte")).connected();
    const emptied = vi.spyOn(client, "emptyTrash");

    page.click("Empty Trash");
    expect(await answerDialog("Empty the Trash?", "Cancel")).toBe(
      "Everything in the Trash is deleted for good.",
    );
    await until(() => expect(document.querySelector("dialog")).toBeNull());
    await new Promise((resolve) => setTimeout(resolve));
    expect(emptied).not.toHaveBeenCalled();

    page.click("Empty Trash");
    await answerDialog("Empty the Trash?", "Empty Trash");
    await until(() => expect(page.text()).toContain("The Trash is empty."));
    expect(emptied).toHaveBeenCalledOnce();
    expect(page.all(".entries li")).toEqual([]);
    expect(page.control("Empty Trash")).toBeUndefined();
  });

  it("keeps its rows on screen while it lists again", {
    timeout: 30_000,
  }, async () => {
    const page = await trashPage();
    const trash = () =>
      page.views.homes.find((h) => h.selected)?.files.trash?.kind;

    page.choose("ideas.md", "Put back");
    await until(() => expect(trash()).toBe("loading"));
    page.flushSync();
    expect(page.all(".entries li")).toHaveLength(2);
    expect(page.text()).not.toContain("Loading");
    await until(() => expect(page.all(".entries li")).toHaveLength(1));
  });

  it("says why it failed to list", { timeout: 30_000 }, async () => {
    const { views, show, all, control } = await start("sandbox_in_force");
    const laptop = views.homes.find((h) => h.name === "Work laptop")!;
    const calls = () =>
      views.homes.find((h) => h.id === laptop.id)?.files.changes_files;
    await until(() => expect(calls()).toBe(true));

    // A computer's, which has none, as an address may still ask.
    show("", null, laptop.id, true);
    await until(() =>
      expect(all(".callout p")).toEqual(["This computer has no Trash."]),
    );
    expect(all(".entries li")).toEqual([]);
    expect(control("Try again")).toBeDefined();
  });
});

describe("a folder's pages, on the fake", () => {
  const many = "render-cost/many";

  /**
   * The Files page on the fake, its cloud home awake and given `many`, a
   * folder of 1,000 files, ten pages; the home's id; and the pager's words,
   * and the number of the page shown.
   */
  async function manyPage() {
    const page = await start("connections_none");
    page.dispatch({
      kind: "send",
      chat: null,
      text: "render-cost:files",
      model: null,
    });
    const replied = () =>
      page.views.blocks.items.some(
        ({ content }) => content.kind === "assistant" && !content.streaming,
      );
    await until(() => expect(replied()).toBe(true));
    const home = page.views.homes.find((h) => h.selected)!.id;
    const pager = () => page.all(".pager :is(.step, li)").join(" ");
    const current = () =>
      words(page.target.querySelector(".pager [aria-current=page]")!);
    return { ...page, home, pager, current };
  }

  /** The words of the first and the last entry the list shows. */
  const ends = (rows: (string | undefined)[]) => [rows[0], rows.at(-1)];

  it("shows a folder of more than 100 by pages of 100, with a pager", {
    timeout: 30_000,
  }, async () => {
    const page = await manyPage();
    page.open(`/files/${page.home}?path=${many}`);
    await until(() => expect(page.all(".entries li")).toHaveLength(100));
    expect(ends(page.all(".entries li"))).toEqual([
      "file-0001.txt 2 bytes",
      "file-0100.txt 2 bytes",
    ]);
    const nav = page.target.querySelector("nav.pager");
    expect(nav?.getAttribute("aria-label")).toBe("Pages");
    expect(page.pager()).toBe("Previous 1 2 … 10 Next");
    // Neither the page shown nor Previous, on the first, is a link.
    expect(page.current()).toBe("1");
    expect(page.target.querySelector(".pager [aria-current]")?.tagName).toBe(
      "SPAN",
    );
    const previous = page.control("Previous");
    expect(previous?.hasAttribute("href")).toBe(false);
    expect(previous?.getAttribute("aria-disabled")).toBe("true");
    expect(page.control("Next")?.getAttribute("href")).toBe(
      `/files/${page.home}?path=${many}&page=2`,
    );
  });

  it("turns the page by Next and by a number, then focuses the path", {
    timeout: 30_000,
  }, async () => {
    const page = await manyPage();
    page.open(`/files/${page.home}?path=${many}`);
    await until(() => expect(page.all(".entries li")).toHaveLength(100));

    page.click("Next");
    expect(location.search).toBe(`?path=${many}&page=2`);
    expect(ends(page.all(".entries li"))).toEqual([
      "file-0101.txt 2 bytes",
      "file-0200.txt 2 bytes",
    ]);
    expect(page.pager()).toBe("Previous 1 2 3 … 10 Next");
    const crumb = page.target.querySelector(".crumbs [aria-current=page]");
    await until(() => expect(document.activeElement).toBe(crumb));
    expect(words(crumb!)).toBe("many");

    page.click("10");
    expect(location.search).toBe(`?path=${many}&page=10`);
    expect(ends(page.all(".entries li"))).toEqual([
      "file-0901.txt 2 bytes",
      "file-1000.txt 2 bytes",
    ]);
    expect(page.pager()).toBe("Previous 1 … 9 10 Next");
    expect(page.current()).toBe("10");
    expect(page.control("Next")?.getAttribute("aria-disabled")).toBe("true");
    expect(page.control("Previous")?.getAttribute("href")).toBe(
      `/files/${page.home}?path=${many}&page=9`,
    );
  });

  it("closes a file back to the page it was opened from", {
    timeout: 30_000,
  }, async () => {
    const page = await manyPage();
    const at = `/files/${page.home}?path=${many}`;
    page.open(`${at}&page=3`);
    await until(() => expect(page.all(".entries li")).toHaveLength(100));
    expect(page.current()).toBe("3");

    page.click("file-0201.txt 2 bytes");
    expect(location.search).toBe(
      `?path=${many}&file=${many}/file-0201.txt&page=3`,
    );
    await until(() => expect(page.control("Back to many")).toBeDefined());
    expect(page.control("Back to many")?.getAttribute("href")).toBe(
      `${at}&page=3`,
    );
    page.click("Back to many");
    await until(() => expect(page.all(".entries li")).toHaveLength(100));
    expect(page.all(".entries li")[0]).toBe("file-0201.txt 2 bytes");
    expect(page.current()).toBe("3");
  });

  it("opens the Trash with the way back to the page", {
    timeout: 30_000,
  }, async () => {
    const page = await manyPage();
    const at = `/files/${page.home}?path=${many}`;
    page.open(`${at}&page=4`);
    await until(() => expect(page.all(".entries li")).toHaveLength(100));
    page.click("Trash");
    expect(location.search).toBe(`?path=${many}&page=4&trash`);
    await until(() => expect(page.control("Back to many")).toBeDefined());
    expect(page.control("Back to many")?.getAttribute("href")).toBe(
      `${at}&page=4`,
    );
  });

  it("shows the last page for a number past it", {
    timeout: 30_000,
  }, async () => {
    const page = await manyPage();
    page.open(`/files/${page.home}?path=${many}&page=99`);
    await until(() => expect(page.all(".entries li")).toHaveLength(100));
    expect(page.all(".entries li")[0]).toBe("file-0901.txt 2 bytes");
    expect(page.current()).toBe("10");
    // The address stays as it was; the links go from the last page.
    expect(location.search).toBe(`?path=${many}&page=99`);
    expect(page.control("file-0901.txt 2 bytes")?.getAttribute("href")).toBe(
      `/files/${page.home}?path=${many}&file=${many}/file-0901.txt&page=10`,
    );
  });

  it("keeps the page as hidden entries show and hide, past it the last", {
    timeout: 30_000,
  }, async () => {
    const page = await manyPage();
    const { connected } = await import("../lib/views.svelte");
    await (await connected()).makeFolder(page.home, `${many}/.cache`);
    page.open(`/files/${page.home}?path=${many}&page=11`);
    await until(() => expect(page.all(".entries li")).toHaveLength(100));
    expect(page.current()).toBe("10");

    page.click("Show hidden (1)");
    expect(page.all(".entries li")).toEqual(["file-1000.txt 2 bytes"]);
    expect(page.pager()).toBe("Previous 1 … 10 11 Next");
    expect(page.current()).toBe("11");

    page.click("Hide hidden");
    expect(page.all(".entries li")[0]).toBe("file-0901.txt 2 bytes");
    expect(page.current()).toBe("10");
  });

  /**
   * The Files page on the fake, its cloud home awake, with `count` folders,
   * from `f-001`, made in the folder at `path`; and the home's id.
   */
  async function withFolders(path: string, count: number) {
    const page = await start("connections_none");
    const home = page.views.homes.find((h) => h.selected)!.id;
    const client = await (await import("../lib/views.svelte")).connected();
    await Promise.all(
      Array.from({ length: count }, (_, i) =>
        client.makeFolder(home, `${path}/f-${`${i + 1}`.padStart(3, "0")}`),
      ),
    );
    return { ...page, home };
  }

  it("shows no pager for 100 entries or fewer", {
    timeout: 30_000,
  }, async () => {
    const page = await withFolders("notes/drafts", 100);
    page.open(`/files/${page.home}?path=notes/drafts&page=2`);
    await until(() => expect(page.all(".entries li")).toHaveLength(100));
    expect(page.target.querySelector(".pager")).toBeNull();
  });

  it("says a folder holds more on its last page alone", {
    timeout: 30_000,
  }, async () => {
    // `notes/daily` says it holds more: with these, 103 entries.
    const page = await withFolders("notes/daily", 101);
    const more = "This folder holds more files than shown here.";
    page.open(`/files/${page.home}?path=notes/daily`);
    await until(() => expect(page.all(".entries li")).toHaveLength(100));
    expect(page.text()).not.toContain(more);

    page.click("Next");
    expect(page.all(".entries li")).toEqual([
      "f-101",
      expect.stringMatching(/^2026-11-17\.md /),
      expect.stringMatching(/^2026-11-18\.md /),
    ]);
    expect(page.text()).toContain(more);
  });

  it("carries the page on a file's link, but not a folder's nor a crumb", {
    timeout: 30_000,
  }, async () => {
    const page = await withFolders("notes/daily", 101);
    const at = `/files/${page.home}`;
    page.open(`${at}?path=notes/daily&page=2`);
    await until(() => expect(page.all(".entries li")).toHaveLength(3));
    const hrefs = (selector: string) =>
      [...page.target.querySelectorAll(selector)].map((a) =>
        a.getAttribute("href"),
      );
    expect(hrefs(".entries a")).toEqual([
      `${at}?path=notes/daily/f-101`,
      `${at}?path=notes/daily&file=notes/daily/2026-11-17.md&page=2`,
      `${at}?path=notes/daily&file=notes/daily/2026-11-18.md&page=2`,
    ]);
    expect(hrefs(".crumbs a")).toEqual([at, `${at}?path=notes`]);
  });
});
