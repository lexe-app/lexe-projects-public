// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 30_000, interval: 5 });
const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();

let unmountAll = () => {};
afterEach(() => {
  unmountAll();
  unmountAll = () => {};
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * The fake in `scenario`, and its Files page at the file `path`, opened from
 * the folder that holds it, on the home named `on`, or where new chats go;
 * with the app's toaster, and what a person does to edit the file.
 */
async function start(scenario: FakeScenario, path: string, on?: string) {
  vi.resetModules();
  const { views } = await startFake(scenario);
  const { Client } = await import("../../wasm/lexe_bot_wasm.js");
  const dispatched = vi.spyOn(Client.prototype, "dispatch");
  const opened = vi.spyOn(HTMLDialogElement.prototype, "showModal");
  // The page, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Page = (await import("./FilesPage.svelte")).default;
  const Toaster = (await import("../ui/Toaster.svelte")).default;
  const { parentPath } = await import("./files");
  const { edits } = await import("./edit.svelte");
  const { filesPath, followLink, navigate, parseRoute, router } = await import(
    "../lib/router.svelte"
  );
  await until(() => expect(views.homes.length).toBeGreaterThan(0));
  const home = () =>
    views.homes.find((h) => (on ? h.name === on : h.selected))!;

  const folder = filesPath(home().id, parentPath(path));
  navigate(folder, { replace: true });
  navigate(filesPath(home().id, parentPath(path), path));
  const target = document.body.appendChild(document.createElement("div"));
  const toaster = mount(Toaster, { target: document.body });
  const page = mount(Page, {
    target,
    props: {
      get route() {
        const route = parseRoute(router.path, router.search);
        if (route.page !== "files") throw new Error(`Left for ${router.path}`);
        return route;
      },
    },
  });
  unmountAll = () => {
    unmount(page);
    unmount(toaster);
  };

  const file = () => home().files.file;
  /** The file's text, as the core shows it. */
  const text = () => {
    const state = file()?.state;
    return state?.kind === "text" ? state.text : undefined;
  };
  await until(() => {
    expect(text()).toBeDefined();
    expect(home().files.folder?.state.kind).toBe("listed");
  });
  flushSync();

  const all = (selector: string) =>
    [...target.querySelectorAll(selector)].map(words);
  const box = () => target.querySelector("pre")!;
  /** The word that shows on Save. */
  const saveWord = () => all(".word:not(.away)")[0];
  /** The button or link that shows as `name`. */
  const control = (name: string) =>
    [...target.querySelectorAll<HTMLElement>("button, a")]
      .filter((e) => !e.closest(".actions.away"))
      .find((e) => words(e.querySelector(".word:not(.away)") ?? e) === name);
  const click = (name: string) => {
    const found = control(name);
    if (!found) throw new Error(`No ${name}: ${words(target)}`);
    found.click();
    flushSync();
  };
  const type = (typed: string) => {
    box().textContent = typed;
    box().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  /** Presses Edit, then types `typed` in the text's place. */
  const editTo = async (typed: string) => {
    click("Edit");
    await until(() => expect(document.activeElement).toBe(box()));
    type(typed);
  };
  const editable = () => box().getAttribute("contenteditable");
  /** Waits until the edit has ended, and may begin again. */
  const ended = () =>
    until(() => {
      expect(target.querySelector("[contenteditable]")).toBeNull();
      expect(control("Edit")).toBeDefined();
    });
  /** How many saves the core was asked for. */
  const saves = () =>
    dispatched.mock.calls.filter(([intent]) => intent.kind === "save_file")
      .length;
  const toasted = () => [...document.querySelectorAll(".toast p")].map(words);
  /** The title of each question asked so far. */
  const asked = () =>
    opened.mock.contexts.map((e) => words((e as Element).querySelector("h2")!));
  /** Where the page is, by the browser and the router alike. */
  const address = () => {
    const at = location.pathname + location.search;
    expect(router.path + router.search).toBe(at);
    return at;
  };
  /** Moves through history as the browser's buttons do. */
  const back = () => {
    history.back();
    flushSync();
  };
  const forward = () => {
    history.forward();
    flushSync();
  };
  /** Follows a link to `to`. */
  const follow = (to: string) => {
    followLink(new MouseEvent("click"), to);
    flushSync();
  };
  /** Checks that the page is at `at` still, with `typed` being edited. */
  const goesOn = (at: string, typed: string) => {
    expect(dialog()).toBeNull();
    expect(address()).toBe(at);
    expect(editable()).toBe("plaintext-only");
    expect(box().textContent).toBe(typed);
  };
  /** The size that the folder's list gives the entry `name`. */
  const listedSize = (name: string) => all(`[data-entry="${name}"] .detail`)[0];
  /** Whether the page has the browser ask before its tab closes. */
  const holdsTab = () => {
    flushSync();
    const e = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(e);
    return e.defaultPrevented;
  };
  /** The button in the page's head that opens the menu of homes. */
  const picker = () =>
    target.querySelector<HTMLElement>(".home-pick [aria-haspopup=menu]")!;
  /** What the picker shows, and its label to a screen reader. */
  const picked = () => [words(picker()), picker().getAttribute("aria-label")];
  const homeRows = () => [
    ...target.querySelectorAll<HTMLElement>(
      ".home-pick [role=menu] [role=menuitemradio]",
    ),
  ];
  const pressPicker = () => {
    picker().click();
    flushSync();
  };
  /** The names of the homes checked in the picker's menu. */
  const checkedHomes = () => {
    pressPicker();
    const checked = homeRows().filter(
      (row) => row.getAttribute("aria-checked") === "true",
    );
    pressPicker();
    return checked.map(words);
  };
  /** Picks the home named `name` in the page's head. */
  const pickHome = (name: string) => {
    pressPicker();
    homeRows()
      .find((row) => words(row) === name)!
      .click();
    flushSync();
  };
  return {
    address,
    all,
    asked,
    back,
    box,
    checkedHomes,
    click,
    control,
    editable,
    edits,
    editTo,
    ended,
    file,
    filesPath,
    folder,
    follow,
    forward,
    goesOn,
    holdsTab,
    home,
    homeRows,
    listedSize,
    picked,
    pickHome,
    router,
    saves,
    saveWord,
    target,
    text,
    toasted,
    type,
    views,
  };
}

const dialog = () => document.querySelector("dialog");
/** Answers the dialog titled `title` with `label`, once it opens. */
async function answer(title: string, label: string) {
  await until(() =>
    expect(dialog()?.querySelector("h2")?.textContent).toBe(title),
  );
  const buttons = [...dialog()!.querySelectorAll("button")];
  buttons.find((b) => words(b) === label)!.click();
  await until(() => expect(dialog()).toBeNull());
}

const NOTES = "notes/call-notes.txt";
const CHANGED = "call-notes.txt changed since you opened it";
const GONE = "data.csv no longer exists";
const DISCARD = "Discard changes?";
const SAVING = "call-notes.txt is still saving";

describe("an edit of a file, on the fake", { timeout: 90_000 }, () => {
  it("saves the text, and shows it", async () => {
    const page = await start("connections_none", NOTES);
    const box = page.box();
    await page.editTo("Call Ada\nThen Bob\n");
    page.click("Save");
    expect(page.saveWord()).toBe("Saving");
    await page.ended();
    expect(page.text()).toBe("Call Ada\nThen Bob\n");
    expect(page.box()).toBe(box);
    expect(box.textContent).toBe("Call Ada\nThen Bob\n");
    expect(page.toasted()).toEqual([]);
  });

  it("keeps Windows' line ends", async () => {
    const page = await start("connections_none", "notes/windows.txt");
    const was = page.text()!;
    expect(was).toContain("\r\n");
    expect(page.box().textContent).toBe(was.replaceAll("\r\n", "\n"));
    await page.editTo(`Hello\n${page.box().textContent}`);
    page.click("Save");
    await page.ended();
    expect(page.text()).toBe(`Hello\r\n${was}`);
  });

  it("goes on while its home sleeps, which a save wakes", async () => {
    const page = await start("files_fall_asleep", NOTES);
    const box = page.box();
    await page.editTo("Call Ada\n");
    await until(() => {
      expect(page.home().state.kind).toBe("asleep");
      expect(page.all(".under-text .callout")).toHaveLength(1);
    });
    expect(page.all(".callout")).toHaveLength(1);
    expect(page.all(".under-text p")[0]).toContain("Cloud is asleep.");
    expect(page.box()).toBe(box);
    expect(page.editable()).toBe("plaintext-only");
    expect(box.textContent).toBe("Call Ada\n");

    // Each word that Save shows, in order.
    const shown = [page.saveWord()];
    const button = page.target.querySelector(".words")!;
    new MutationObserver(() => {
      if (page.saveWord() !== shown.at(-1)) shown.push(page.saveWord());
    }).observe(button, { subtree: true, attributeFilter: ["class"] });
    page.click("Save");
    await page.ended();
    // "Saving" shows at first until the core says that the home wakes.
    expect(shown.join(" ")).toMatch(/^Save (Saving )?Waking Saving( Save)?$/);
    expect(page.text()).toBe("Call Ada\n");
    expect(page.box()).toBe(box);
    await until(() => expect(page.all(".callout")).toEqual([]));
  });

  it("keeps the focus in the text as its home is woken", async () => {
    const page = await start("files_fall_asleep", NOTES);
    const box = page.box();
    await page.editTo("Call Ada\n");
    const typed = box.firstChild!;
    getSelection()?.setBaseAndExtent(typed, 5, typed, 8);
    document.dispatchEvent(new Event("selectionchange"));
    await until(() => expect(page.control("Wake now")).toBeDefined());

    // As a browser's press does.
    page.control("Wake now")!.focus();
    expect(document.activeElement).not.toBe(box);
    getSelection()?.removeAllRanges();
    page.click("Wake now");
    expect(document.activeElement).toBe(box);
    expect(getSelection()?.toString()).toBe("Ada");

    await until(() => {
      expect(page.home().state.kind).toBe("online");
      expect(page.all(".callout")).toEqual([]);
    });
    expect(document.activeElement).toBe(box);
    expect(page.editable()).toBe("plaintext-only");
    expect(box.textContent).toBe("Call Ada\n");
    expect(page.saveWord()).toBe("Save");
  });

  it("leaves the focus alone as its home is woken once it ended", async () => {
    const page = await start("files_fall_asleep", NOTES);
    await page.editTo(page.box().textContent);
    page.click("Cancel");
    await page.ended();
    await until(() => expect(page.control("Wake now")).toBeDefined());
    const wake = page.control("Wake now")!;
    wake.focus();
    page.click("Wake now");
    expect(document.activeElement).not.toBe(page.box());
    await until(() => expect(page.home().state.kind).toBe("online"));
    expect(document.activeElement).not.toBe(page.box());
  });

  it("keeps the room of a bar that goes, for that file alone", async () => {
    // happy-dom lays nothing out: a bar is 40px tall, in at least its room.
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(
      function (this: HTMLElement) {
        if (!this.matches(".under-text")) return 0;
        const bars = this.querySelectorAll(".callout").length;
        return Math.max(40 * bars, Number.parseFloat(this.style.minHeight));
      },
    );
    const page = await start("files_fall_asleep", NOTES);
    const slot = () => page.target.querySelector<HTMLElement>(".under-text");
    const padding = () =>
      page.target
        .querySelector<HTMLElement>(".files")
        ?.style.getPropertyValue("--note");
    expect(slot()).toBeNull();
    await page.editTo("Call Ada\n");
    await until(() => expect(page.all(".under-text .callout")).toHaveLength(1));
    await until(() => expect(padding()).toBe("40px"));

    page.click("Save");
    await page.ended();
    await until(() => expect(page.all(".callout")).toEqual([]));
    expect(slot()?.style.minHeight).toBe("40px");
    expect(padding()).toBe("0px");

    // Another file, which has had no bar.
    page.click("notes");
    const entry = () =>
      page.target.querySelector<HTMLElement>('[data-entry="windows.txt"]');
    await until(() => expect(entry()).not.toBeNull());
    entry()!.click();
    await until(() => expect(page.control("Edit")).toBeDefined());
    expect(page.file()?.name).toBe("windows.txt");
    expect(slot()).toBeNull();
  });

  it("keeps the caret out from under a head of any height", async () => {
    // happy-dom lays nothing out: a head whose buttons wrap is 80px tall.
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(
      function (this: HTMLElement) {
        return this.matches(".file-head") ? 80 : 0;
      },
    );
    const page = await start("connections_none", NOTES);
    const padding = () =>
      page.target
        .querySelector<HTMLElement>(".files")
        ?.style.getPropertyValue("--file-head");
    await until(() => expect(padding()).toBe("80px"));

    // The folder, which has no such head.
    page.click("notes");
    await until(() => expect(padding()).toBe(""));
  });

  it("goes on after a save that fails, which says why each time", async () => {
    const page = await start("connections_none", "notes/locked/rates.txt");
    const why =
      "This computer doesn't give lexe.bot permission to change this folder.";
    await page.editTo("Free\n");
    for (const said of [[why], [why, why]]) {
      page.click("Save");
      expect(page.saveWord()).toBe("Saving");
      await until(() => {
        expect(page.saveWord()).toBe("Save");
        expect(page.toasted()).toEqual(said);
      });
      expect(page.editable()).toBe("plaintext-only");
      expect(page.box().textContent).toBe("Free\n");
    }
    expect(page.text()).not.toBe("Free\n");
  });

  it("asks before it replaces a file that changed", async () => {
    const page = await start("files_change", NOTES);
    await page.editTo("Mine\n");
    await until(() =>
      expect(page.all(".under-text p")).toEqual(["This file has changed."]),
    );
    const at = page.address();
    page.click("Save");
    // The save finds out; the page asks nothing before it.
    expect(page.saveWord()).toBe("Saving");
    expect(dialog()).toBeNull();
    await answer(CHANGED, "Keep editing");
    expect(page.saves()).toBe(1);
    expect(page.saveWord()).toBe("Save");
    page.goesOn(at, "Mine\n");

    page.click("Save");
    expect(page.saveWord()).toBe("Saving");
    await answer(CHANGED, "Replace file");
    await page.ended();
    expect(page.saves()).toBe(2);
    expect(page.text()).toBe("Mine\n");
    expect(page.box().textContent).toBe("Mine\n");
  });

  it("gives way to a file that changed once discarded", async () => {
    const page = await start("files_change", NOTES);
    await page.editTo("Mine\n");
    await until(() => expect(page.file()?.newer).toBe("changed"));
    page.click("Save");
    await answer(CHANGED, "Discard changes");
    await page.ended();
    await until(() =>
      expect(page.box().textContent).toContain(
        "Added after you opened this file.",
      ),
    );
    expect(page.box().textContent).not.toContain("Mine");
  });

  it("saves the text of a file that is gone as a new one", async () => {
    const page = await start("files_change", "data.csv");
    await page.editTo("a,b\n1,2\n");
    await until(() =>
      expect(page.all(".under-text p")).toEqual([
        "This file no longer exists.",
      ]),
    );
    const at = page.address();
    page.click("Save");
    expect(page.saveWord()).toBe("Saving");
    expect(dialog()).toBeNull();
    await answer(GONE, "Keep editing");
    expect(page.saves()).toBe(1);
    page.goesOn(at, "a,b\n1,2\n");

    page.click("Save");
    expect(page.saveWord()).toBe("Saving");
    await answer(GONE, "Save as new file");
    await page.ended();
    expect(page.saves()).toBe(2);
    expect(page.text()).toBe("a,b\n1,2\n");
    expect(page.file()?.newer).toBeNull();
    expect(page.all("th")).toEqual(["a", "b"]);
  });

  it("has the folder list the size that a save left", async () => {
    const page = await start("connections_none", NOTES);
    await page.editTo("Call Ada\n");
    page.click("Save");
    await page.ended();
    page.click("Back to notes");
    await until(() =>
      expect(page.listedSize("call-notes.txt")).toBe("9 bytes"),
    );
  });

  it("has the folder list the size of a file it replaced", async () => {
    const page = await start("files_change", NOTES);
    await page.editTo("Mine\n");
    await until(() => expect(page.file()?.newer).toBe("changed"));
    page.click("Save");
    await answer(CHANGED, "Replace file");
    await page.ended();
    page.click("Back to notes");
    await until(() =>
      expect(page.listedSize("call-notes.txt")).toBe("5 bytes"),
    );
  });
});

describe("Edit, on the fake", { timeout: 60_000 }, () => {
  const LAPTOP = "Work laptop";

  it("isn't offered in a folder shared to read", async () => {
    const page = await start(
      "sandbox_in_force",
      "~/Documents/terms.txt",
      LAPTOP,
    );
    const folder = page.home().files.folder?.state;
    expect(folder).toMatchObject({ kind: "listed", read_only: true });
    expect(page.file()?.editable).toBeFalsy();
    expect(page.control("Download")).toBeDefined();
    expect(page.control("Edit")).toBeUndefined();
  });

  it("is offered in a folder shared to change", async () => {
    const page = await start("sandbox_in_force", "~/lexebot/todo.md", LAPTOP);
    await until(() => expect(page.control("Edit")).toBeDefined());
  });

  it("isn't offered for a text too long to edit here", async () => {
    const page = await start("connections_none", "notes/requests.txt");
    expect(page.file()?.editable).toBe(true);
    expect(page.control("Download")).toBeDefined();
    expect(page.control("Edit")).toBeUndefined();
  });

  it("is offered for one that isn't", async () => {
    const page = await start("connections_none", NOTES);
    await until(() => expect(page.control("Edit")).toBeDefined());
  });
});

describe("leaving an edit, on the fake", { timeout: 60_000 }, () => {
  it("asks before it drops changes", async () => {
    const page = await start("connections_none", NOTES);
    const at = page.router.search;
    await page.editTo("Mine\n");
    page.click("notes");
    await answer("Discard changes?", "Keep editing");
    expect(page.router.search).toBe(at);
    expect(page.editable()).toBe("plaintext-only");
    expect(page.box().textContent).toBe("Mine\n");

    page.click("notes");
    await answer("Discard changes?", "Discard");
    await until(() => expect(page.all(".entries li")).toHaveLength(9));
    expect(page.router.search).toBe("?path=notes");
  });

  it("asks while a save is under way", async () => {
    const page = await start("connections_none", NOTES);
    const at = page.router.search;
    await page.editTo("Mine\n");
    page.click("Save");
    page.click("notes");
    const buttons = [...dialog()!.querySelectorAll("button")].map(words);
    expect(buttons).toEqual(["Stay", "Leave"]);
    await answer("call-notes.txt is still saving", "Stay");
    expect(page.router.search).toBe(at);
    await page.ended();
    expect(page.text()).toBe("Mine\n");

    await page.editTo("Yours\n");
    page.click("Save");
    page.click("notes");
    await answer("call-notes.txt is still saving", "Leave");
    await until(() => expect(page.all(".entries li")).toHaveLength(9));
    expect(page.router.search).toBe("?path=notes");
  });

  it("leaves by itself once the save lands", async () => {
    const page = await start("connections_none", NOTES);
    await page.editTo("Mine\n");
    page.click("Save");
    page.click("notes");
    expect(dialog()?.textContent).toContain("is still saving");
    await until(() => {
      expect(dialog()).toBeNull();
      expect(page.router.search).toBe("?path=notes");
    });
    await until(() => expect(page.all(".entries li")).toHaveLength(9));
    expect(page.toasted()).toEqual([]);
  });

  it("stays by itself once the save fails", async () => {
    const page = await start("connections_none", "notes/locked/rates.txt");
    const at = page.router.search;
    await page.editTo("Free\n");
    page.click("Save");
    page.click("notes");
    expect(dialog()?.textContent).toContain("is still saving");
    await until(() => {
      expect(dialog()).toBeNull();
      expect(page.toasted()).toHaveLength(1);
    });
    expect(page.router.search).toBe(at);
    expect(page.saveWord()).toBe("Save");
    expect(page.editable()).toBe("plaintext-only");
    expect(page.box().textContent).toBe("Free\n");
    await until(() => expect(document.activeElement).toBe(page.box()));
  });

  it("asks before Back drops changes", async () => {
    const page = await start("connections_none", NOTES);
    const at = page.address();
    await page.editTo("Mine\n");
    page.back();
    await answer(DISCARD, "Keep editing");
    page.goesOn(at, "Mine\n");

    page.back();
    await answer(DISCARD, "Discard");
    await until(() => expect(page.address()).toBe(page.folder));
    await until(() => expect(page.all(".entries li")).toHaveLength(9));
    expect(page.asked()).toEqual([DISCARD, DISCARD]);
  });

  it("takes Back over a question about changes as an answer to stay", async () => {
    const page = await start("connections_none", NOTES);
    const at = page.address();
    await page.editTo("Mine\n");
    page.back();
    expect(page.asked()).toEqual([DISCARD]);
    page.back();
    await until(() => expect(dialog()).toBeNull());
    page.goesOn(at, "Mine\n");
    expect(page.asked()).toEqual([DISCARD]);

    // The next one asks again.
    page.back();
    await answer(DISCARD, "Keep editing");
    page.goesOn(at, "Mine\n");
  });

  it("takes Forward over a question as an answer to stay", async () => {
    const page = await start("connections_none", NOTES);
    const at = page.address();
    // An entry ahead of the file's.
    page.follow(page.filesPath(page.home().id));
    await until(() => expect(page.file()).toBeNull());
    page.back();
    await until(() => expect(page.control("Edit")).toBeDefined());
    await page.editTo("Mine\n");
    page.click("notes");
    expect(page.asked()).toEqual([DISCARD]);
    page.forward();
    await until(() => expect(dialog()).toBeNull());
    page.goesOn(at, "Mine\n");
    expect(page.asked()).toEqual([DISCARD]);
  });

  it("takes Back over a question about a save as an answer to stay", async () => {
    const page = await start("connections_none", NOTES);
    const at = page.address();
    await page.editTo("Mine\n");
    page.click("Save");
    page.back();
    expect(page.asked()).toEqual([SAVING]);
    page.back();
    await until(() => expect(dialog()).toBeNull());
    expect(page.asked()).toEqual([SAVING]);
    // The save lands, and the page is where it was.
    await page.ended();
    expect(page.address()).toBe(at);
    expect(page.text()).toBe("Mine\n");
  });

  it("takes Back over what a save found as an answer to keep editing", async () => {
    const page = await start("files_change", NOTES);
    const at = page.address();
    await page.editTo("Mine\n");
    await until(() => expect(page.file()?.newer).toBe("changed"));
    page.click("Save");
    await until(() => expect(page.asked()).toEqual([CHANGED]));
    page.back();
    await until(() => expect(dialog()).toBeNull());
    page.goesOn(at, "Mine\n");
    expect(page.asked()).toEqual([CHANGED]);
    expect(page.saveWord()).toBe("Save");
  });

  // Addresses of the one file, between which its editor stays: without its
  // home, and as in another folder.
  it.each([
    ["Back", "its home's alone"],
    ["Forward", "another folder's"],
    ["a link", "its home's alone"],
    ["a link", "another folder's"],
  ])("ends the edit once %s may go to the file at %s", async (way, where) => {
    const page = await start("connections_none", NOTES);
    const was = page.text();
    const here = page.address();
    const other =
      where === "another folder's"
        ? page.filesPath(page.home().id, "", NOTES)
        : page.filesPath(null, "notes", NOTES);
    if (way !== "a link") page.follow(other);
    if (way === "Forward") page.back();
    await until(() => expect(page.control("Edit")).toBeDefined());

    await page.editTo("Mine\n");
    if (way === "Back") page.back();
    else if (way === "Forward") page.forward();
    else page.follow(other);
    await answer(DISCARD, "Discard");
    const to = way === "Back" ? here : other;
    await until(() => expect(page.address()).toBe(to));
    await page.ended();
    expect(page.edits.unsaved).toBe(false);
    expect(page.edits.home).toBeNull();
    expect(page.box().textContent).toBe(was);

    // Nothing is left to ask about.
    page.target.querySelector<HTMLElement>(".ways-back .back")!.click();
    expect(page.address()).not.toContain("file=");
    expect(page.asked()).toEqual([DISCARD]);
  });

  it("has the browser ask before the tab closes over unsaved text", async () => {
    const page = await start("connections_none", NOTES);
    const was = page.box().textContent;
    expect(page.holdsTab()).toBe(false);
    await page.editTo(was);
    expect(page.holdsTab()).toBe(false);
    page.type("Mine\n");
    expect(page.holdsTab()).toBe(true);
    page.type(was);
    expect(page.holdsTab()).toBe(false);

    page.type("Mine\n");
    page.click("Save");
    expect(page.saveWord()).toBe("Saving");
    expect(page.holdsTab()).toBe(true);
    await page.ended();
    expect(page.holdsTab()).toBe(false);
  });

  it("names the page's home in the picker until it goes to another", async () => {
    const page = await start("connections_none", NOTES);
    const at = page.address();
    const home = page.home();
    const other = page.views.homes.find((h) => h.id !== home.id)!;
    expect(page.picked()).toEqual([home.name, `Home: ${home.name}`]);
    expect(page.checkedHomes()).toEqual([home.name]);
    await page.editTo("Mine\n");
    page.pickHome(other.name);
    await answer(DISCARD, "Keep editing");
    page.goesOn(at, "Mine\n");
    expect(page.picked()).toEqual([home.name, `Home: ${home.name}`]);
    expect(page.checkedHomes()).toEqual([home.name]);

    page.pickHome(other.name);
    await answer(DISCARD, "Discard");
    await until(() => {
      expect(page.address()).toBe(page.filesPath(other.id));
      expect(page.picked()).toEqual([other.name, `Home: ${other.name}`]);
    });
    expect(page.checkedHomes()).toEqual([other.name]);
  });

  it("only closes the picker's menu when its own home is picked", async () => {
    const page = await start("connections_none", NOTES);
    const at = page.address();
    await page.editTo("Mine\n");
    page.pickHome(page.home().name);
    expect(page.homeRows()).toEqual([]);
    expect(page.asked()).toEqual([]);
    page.goesOn(at, "Mine\n");
  });
});
