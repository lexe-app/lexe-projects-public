// @vitest-environment happy-dom
import { flushSync, tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  HomeView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { navigate, parseRoute, router } from "../lib/router.svelte";
import { connect, views } from "../lib/views.svelte";
import { diskRow } from "../main/homes";
import Main from "../main/Main.svelte";
import { until } from "../test/app";
import { creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";
import { verificationView } from "../test/verification";
import { ABOUT_TITLE } from "./about";
import { memoryBlock } from "./memory";
import SettingsPage from "./SettingsPage.svelte";
import {
  ADD_EMAIL,
  homeTitle,
  type Section,
  sectionTitle,
  settingsPath,
} from "./sections";

connect({ subscribe() {}, dispatch() {} } as unknown as Client);
/** What observes a size, which happy-dom has no layout to call. */
const observers = new Set<() => void>();
class Resized {
  look: () => void;
  constructor(look: () => void) {
    this.look = look;
  }
  observe() {
    observers.add(this.look);
  }
  disconnect() {
    observers.delete(this.look);
  }
}
/** Has the page measure itself again, as a change of its size does. */
function resize() {
  for (const look of observers) look();
  flushSync();
}

beforeEach(() => {
  vi.stubGlobal("Notification", { permission: "default" });
  vi.stubGlobal("ResizeObserver", Resized);
});
afterEach(() => {
  vi.unstubAllGlobals();
  views.settings = null;
  views.homes = [];
  views.credits = null;
  views.passwordChanged = null;
  navigate("/", { replace: true });
});

/** Waits for the element `id` to have focus. */
const focused = (id: string) =>
  until(() => expect(document.activeElement?.id).toBe(id));

/** Hides the navbar, as the page's style does where it hasn't the width. */
function narrow() {
  const style = document.createElement("style");
  style.textContent = "nav[aria-label='Settings sections'] { display: none }";
  document.body.append(style);
}

const account = {
  number: "1234 567 894",
  email: null,
  email_refused: false,
  changing_password: false,
  deletion: null,
  email_change: null,
  sync: { state: { kind: "live" } },
  file_cache: "mb100",
  model_consent: true,
} as AccountView;

const settings = {
  model: null,
  model_fixed: false,
  new_chat_model: null,
  mode: "ask",
  send: {
    mode: "ask",
    label: "Before the agent sends mail",
    detail: "",
    mail: "",
    confirm: { title: "", body: "", action: "" },
  },
  memory: true,
  about: {
    name: null,
    max_name_chars: 60,
    tz: null,
    name_changed: null,
    tz_changed: null,
  },
  deposit: { kind: "not_kept", reason: { kind: "never_opened" } },
  earlier_deposits: [],
  verification: verificationView(),
  version: "lexe.bot 0.1.2",
} as SettingsView;

const home = (id: string, name: string): HomeView => ({
  id,
  name,
  kind: "machine",
  state: { kind: "asleep" },
  selected: false,
  disk: null,
  deletion: null,
  sandbox: null,
  update: null,
  files_gone_before: null,
  connections: [],
  connectors: [],
  connect: { can: null, flow: null, listed: null },
  new_chat: { kind: "plain", suggestions: [] },
  files: {
    folder: null,
    file: null,
    changes_files: false,
    has_trash: false,
    trash: null,
  },
  memory: { text: "", entries: [], len: 0, max_len: 8000, changed: null },
  secrets: { kept: [], change: null, sets_uses: false },
  level: null,
  enclave: null,
});

const words = (e: Element | null | undefined) => e?.textContent?.trim();

/** Settings at `section`'s page, and its navbar. */
function page(section: Section = "account") {
  const shown = render(SettingsPage, { section, account, ondelete: () => {} });
  return { ...shown, ...parts(shown.target) };
}

/** The section that shows: the others are there, hidden. */
const SHOWN = ".sections > section:not([hidden])";

/** What a page of Settings in `target` shows, and its navbar. */
function parts(target: HTMLElement) {
  const nav = () =>
    target.querySelector<HTMLElement>("nav[aria-label='Settings sections']")!;
  const all = (selector: string, within: ParentNode = target) =>
    [...within.querySelectorAll<HTMLElement>(selector)].map(words);
  /** The navbar's sections, and the chosen one's subsections. */
  const entries = () => all("a", nav());
  const subsections = () => all("button", nav());
  const entry = (name: string) =>
    [...nav().querySelectorAll<HTMLElement>("a, button")].find(
      (e) => words(e) === name,
    )!;
  /** The section marked, and the subsection. */
  const chosen = () => words(nav().querySelector("[aria-current=page]"));
  const current = () => words(nav().querySelector("[aria-current=location]"));
  /** The titles of the sections that show. */
  const sections = () => all(`${SHOWN} h2`);
  /** The titles of the cards of the section that shows. */
  const cards = () => all(`${SHOWN} > .cards > section > h3`);
  return {
    nav,
    all,
    entries,
    subsections,
    entry,
    chosen,
    current,
    sections,
    cards,
  };
}

/** The app at `path`, where `press` follows the page's own links. */
function app(path: string) {
  navigate(path);
  const { target, set, leave } = render(Main, {
    route: parseRoute(path),
    account,
  });
  const follow = async () => {
    set({ route: parseRoute(router.path) });
    await tick();
    flushSync();
  };
  const press = (e: HTMLElement) => {
    e.click();
    return follow();
  };
  return { target, press, follow, leave, ...parts(target) };
}

/**
 * Lays the page's scrolling box out 800 px high, with the subsection at each
 * of `tops` that far down its content, `content` px long.
 */
function lay(target: HTMLElement, tops: number[], content: number) {
  const scroller = target.querySelector<HTMLElement>(".settings")!;
  Object.defineProperty(scroller, "clientHeight", {
    configurable: true,
    value: 800,
  });
  Object.defineProperty(scroller, "scrollHeight", {
    configurable: true,
    value: content,
  });
  const scrollTo = vi.fn();
  scroller.scrollTo = scrollTo;
  const rect = (top: number) => () => ({ top }) as DOMRect;
  scroller.getBoundingClientRect = rect(0);
  const cards = target.querySelectorAll<HTMLElement>(
    `${SHOWN} > .cards > .card`,
  );
  expect(cards).toHaveLength(tops.length);
  cards.forEach((card, i) => {
    card.getBoundingClientRect = () => rect(tops[i] - scroller.scrollTop)();
  });
  const scroll = (scrolled: number) => {
    scroller.scrollTop = scrolled;
    scroller.dispatchEvent(new Event("scroll"));
    flushSync();
  };
  return { scroll, scrollTo, scroller };
}

describe("Settings' navbar", () => {
  it("lists the five sections, Agent and Verification once they come", () => {
    const { entries, chosen } = page();
    expect(entries()).toEqual(["Account", "Homes", "This device"]);

    views.settings = settings;
    flushSync();
    expect(entries()).toEqual([
      "Account",
      "Agent",
      "Homes",
      "This device",
      "Verification",
    ]);
    expect(chosen()).toBe("Account");
  });

  it("lists the chosen section's titles under it, as the page has them", () => {
    views.settings = settings;
    views.homes = [home("cloud", "Cloud"), home("laptop", "Work laptop")];
    const listed = (section: Section) => {
      const { subsections, sections, chosen, entries, all, nav } =
        page(section);
      expect(sections()).toEqual([chosen()]);
      expect(all("li:has([aria-current=page]) button", nav())).toEqual(
        subsections(),
      );
      expect(entries()).toHaveLength(5);
      return subsections();
    };
    expect(listed("account")).toEqual([
      "Account number",
      "Email",
      "Password",
      "Recovery code",
      "About you",
    ]);
    expect(listed("agent")).toEqual([
      "Model for new chats",
      "Approvals",
      "While you're away",
      "Memory",
    ]);
    expect(listed("homes")).toEqual(["Cloud", "Work laptop"]);
    expect(listed("device")).toEqual([
      "Appearance",
      "Notifications",
      "Files kept on this device",
      "Lock and sign out",
    ]);
    expect(listed("verification")).toEqual([
      "Cloud",
      "The key service",
      "The models",
      "What Lexe's servers hold",
      ...(settings.verification.computer ? ["A computer of yours"] : []),
      "Check for yourself",
    ]);
  });

  it("follows a home that comes, goes or is renamed", async () => {
    views.homes = [home("cloud", "Cloud")];
    const { subsections } = page("homes");
    views.homes = [home("cloud", "Cloud"), home("laptop", "Work laptop")];
    await until(() => expect(subsections()).toEqual(["Cloud", "Work laptop"]));
    views.homes = [home("laptop", "Desk")];
    await until(() => expect(subsections()).toEqual(["Desk"]));
  });

  it("goes to a section's address, its title focused", async () => {
    views.settings = settings;
    const { target, entry, chosen, sections, press, follow } =
      app("/settings/account");
    expect([chosen(), sections()]).toEqual(["Account", ["Account"]]);
    const visits = history.length;

    for (const [name, section] of [
      ["Homes", "homes"],
      ["Verification", "verification"],
    ] as const) {
      expect(entry(name).getAttribute("href")).toBe(settingsPath(section));
      await press(entry(name));
      expect(location.pathname).toBe(settingsPath(section));
      expect([chosen(), sections()]).toEqual([name, [name]]);
      await focused(sectionTitle(section));
    }
    expect(history.length).toBe(visits + 2);

    // Back goes to the section before.
    history.back();
    await until(() => expect(router.path).toBe("/settings/homes"));
    await follow();
    expect(chosen()).toBe("Homes");
    expect(target.querySelectorAll(".settings")).toHaveLength(1);
  });

  it("marks the subsection in view as the page scrolls", () => {
    views.settings = settings;
    const { target, current } = page("account");
    const { scroll } = lay(target, [120, 220, 400, 560, 760], 2600);
    scroll(0);
    expect(current()).toBe("Account number");
    scroll(350);
    expect(current()).toBe("Password");
    scroll(1800);
    expect(current()).toBe("About you");
  });

  it("keeps the subsection clicked marked until the page comes to it by itself", () => {
    views.settings = settings;
    const { target, entry, current } = page("account");
    const { scroll } = lay(target, [120, 220, 400, 560, 760], 1000);
    const address = location.href;
    scroll(0);

    // As far as the page goes, 200 px, which is short of its place.
    entry("Password").click();
    flushSync();
    expect(current()).toBe("Password");
    expect(document.activeElement?.id).toBe("password-title");
    expect(location.href).toBe(address);
    scroll(50);
    expect(current()).toBe("Password");
    scroll(200);
    // The page's end has "About you" in view, and on the way up from it
    // "Recovery code", then "Password" itself.
    for (const scrolled of [100, 81, 80]) {
      scroll(scrolled);
      expect(current()).toBe("Password");
    }
    scroll(44);
    expect(current()).toBe("Email");
    scroll(100);
    expect(current()).toBe("Recovery code");
  });

  it("keeps the subsection clicked marked through a wheel on the way", () => {
    views.settings = settings;
    const { target, entry, current } = page("account");
    const { scroll, scroller } = lay(target, [120, 220, 400, 560, 760], 1000);
    scroll(0);
    entry("Password").click();
    scroll(50);
    scroller.dispatchEvent(new Event("wheel"));
    scroll(46);
    expect(current()).toBe("Password");
    scroll(200);
    expect(current()).toBe("Password");
  });

  it("marks what is in view once the user takes the page back on the way", () => {
    views.settings = settings;
    const { target, entry, current } = page("account");
    const { scroll } = lay(target, [120, 220, 400, 560, 760], 1000);
    scroll(0);
    entry("Password").click();
    scroll(50);
    scroll(26);
    expect(current()).toBe("Password");
    scroll(25);
    expect(current()).toBe("Email");
  });

  it("marks what is in view where a scroll ends short of the subsection", async () => {
    views.settings = settings;
    const { target, entry, current } = page("account");
    const { scroll, scroller } = lay(target, [120, 220, 400, 560, 760], 1000);
    const end = () => scroller.dispatchEvent(new Event("scrollend"));
    /** Two frames, by which the page has looked whether it moves on. */
    const frames = async () => {
      for (let i = 0; i < 2; i++) await new Promise(requestAnimationFrame);
      flushSync();
    };
    scroll(0);
    entry("Password").click();
    scroll(110);
    expect(current()).toBe("Password");
    end();
    await frames();
    expect(current()).toBe("Recovery code");

    // One that moves on, as after a wheel, keeps it, and so does one that
    // gets there.
    entry("Password").click();
    scroll(120);
    end();
    scroll(130);
    await frames();
    expect(current()).toBe("Password");
    scroll(200);
    end();
    await frames();
    expect(current()).toBe("Password");
  });

  it("keeps the subsection clicked marked as the page changes size", () => {
    views.settings = settings;
    const { target, entry, current } = page("account");
    const tops = [120, 220, 400, 560, 760];
    const { scroll } = lay(target, tops, 1000);
    scroll(0);
    entry("Password").click();
    scroll(200);
    // The last card is lower, and "Recovery code" in view.
    tops[4] = 1100;
    tops[3] = 1000;
    resize();
    expect(current()).toBe("Password");
    scroll(170);
    expect(current()).toBe("Password");
  });

  it("keeps the subsection clicked marked as another comes, not once it goes", async () => {
    const without: SettingsView = {
      ...settings,
      deposit: { kind: "no_cloud_home" },
    };
    views.settings = without;
    const { target, entry, current, subsections } = page("agent");
    const { scroll } = lay(target, [120, 220, 400], 850);
    scroll(0);
    // The page's end, 50 px down, has "Memory" in view, as has 25 px.
    entry("Approvals").click();
    scroll(50);
    views.settings = settings;
    await until(() => expect(subsections()).toHaveLength(4));
    lay(target, [120, 220, 400, 560], 850);
    scroll(25);
    expect(current()).toBe("Approvals");

    entry("While you're away").click();
    scroll(50);
    expect(current()).toBe("While you're away");
    views.settings = without;
    await until(() => expect(subsections()).toHaveLength(3));
    flushSync();
    expect(current()).toBe("Memory");
  });

  it("marks no subsection while the page has no room to scroll", () => {
    views.settings = settings;
    const { target, nav, entry, current, chosen } = page("account");
    const tops = [120, 220, 400, 560, 700];
    /** Gives the page `content` px, in its view of 800 px. */
    const size = (content: number) => {
      const laid = lay(target, tops, content);
      resize();
      return laid;
    };
    const marked = () =>
      [...nav().querySelectorAll("[aria-current]")].map(words);

    for (const content of [700, 800, 801]) {
      size(content);
      expect(marked()).toEqual(["Account"]);
    }
    // Any room gives the mark, without a click, and none takes it away.
    size(802);
    expect(marked()).toEqual(["Account", "Account number"]);
    size(800);
    expect(marked()).toEqual(["Account"]);

    // A click there focuses the title and marks nothing, then or later.
    entry("Password").click();
    flushSync();
    expect(document.activeElement?.id).toBe("password-title");
    expect(marked()).toEqual(["Account"]);
    size(1000);
    expect(current()).toBe("Account number");

    // Nor does a mark from a click outlive the page's room.
    entry("Password").click();
    flushSync();
    expect(current()).toBe("Password");
    size(800);
    expect(current()).toBeUndefined();
    size(1000);
    expect(current()).toBe("Account number");
    expect(chosen()).toBe("Account");
  });

  it("scrolls to the subsection clicked, or for the first to the top", () => {
    views.settings = settings;
    const { target, entry } = page("account");
    const { scroll, scrollTo } = lay(target, [120, 220, 400, 560, 760], 2600);
    scroll(0);
    const top = (name: string) => {
      entry(name).click();
      return scrollTo.mock.lastCall?.[0].top;
    };
    expect(top("Password")).toBe(400);
    scroll(400);
    expect(top("About you")).toBe(760);
    expect(top("Account number")).toBe(0);
  });

  it("scrolls itself just far enough to show the marked entry, clear of its fade", () => {
    views.settings = settings;
    const { target, nav, entry, subsections } = page("account");
    // A navbar 132 px high, whose entries are 32 px each, one under another.
    const names = subsections();
    Object.defineProperty(nav(), "clientHeight", { value: 132 });
    names.forEach((name, i) => {
      Object.defineProperty(entry(name!), "offsetTop", { value: 32 * i });
      Object.defineProperty(entry(name!), "offsetHeight", { value: 32 });
    });
    lay(target, [120, 220, 400, 560, 760], 1000).scroll(0);
    nav().scrollTop = 0;
    const go = (i: number) => {
      entry(names[i]!).click();
      flushSync();
      return nav().scrollTop;
    };

    expect(go(1)).toBe(0);
    expect(go(4)).toBe(5 * 32 + 32 - 132);
    expect(go(3)).toBe(5 * 32 + 32 - 132);
    expect(go(2)).toBe(2 * 32 - 32);
  });
});

describe("Settings, going between its sections", () => {
  it("is at Account's address from the first, with no step to go back over", async () => {
    const visits = history.length;
    const { entry, chosen, press, follow } = app("/settings");
    await follow();
    expect(location.pathname).toBe("/settings/account");
    expect(chosen()).toBe("Account");
    await press(entry("Account"));
    expect(history.length).toBe(visits + 1);
  });

  it("hides every section but the one that shows", () => {
    views.settings = settings;
    const { target, set } = page();
    for (const section of ["homes", "verification", "account"] as const) {
      set({ section });
      const hidden = [...target.querySelectorAll(".sections > section")].filter(
        (box) => box.hasAttribute("hidden"),
      );
      expect(hidden).toHaveLength(4);
      expect(target.querySelector(SHOWN)?.getAttribute("aria-labelledby")).toBe(
        sectionTitle(section),
      );
    }
  });

  it("starts each at its top, and the chosen one again on its click", async () => {
    const { target, entry, press } = app("/settings/account");
    const { scroller, scroll, scrollTo } = lay(
      target,
      [120, 220, 400, 560],
      2600,
    );
    scroll(700);
    await press(entry("Account"));
    await until(() =>
      expect(scrollTo).toHaveBeenCalledWith(
        expect.objectContaining({ top: 0 }),
      ),
    );
    expect(scroller.scrollTop).toBe(700);
    await press(entry("Homes"));
    expect(scroller.scrollTop).toBe(0);
  });

  it("follows a link from elsewhere on the page to another section", async () => {
    const disk = {
      label: "Disk",
      usage: "37 GB of 40 GB used",
      fraction: 0.925,
      warning: { title: "Almost full", body: "" },
    };
    const cloud = { ...home("cloud", "Cloud"), disk } as HomeView;
    views.homes = [cloud];
    views.credits = creditsView(null);
    const { target, press, sections } = app("/settings/account");
    await press(target.querySelector<HTMLElement>(".sidebar .notice a")!);
    expect(location.pathname).toBe("/settings/homes");
    expect(sections()).toEqual(["Homes"]);
    await focused(diskRow(cloud));
  });

  it("goes to Account from the account's menu with no step or scroll", async () => {
    const { target, press, follow } = app("/settings");
    await follow();
    const visits = history.length;
    const { scroller, scroll, scrollTo } = lay(
      target,
      [120, 220, 400, 560],
      2600,
    );
    scroll(700);
    const menu = async () => {
      target.querySelector<HTMLElement>(".sidebar .account")!.click();
      flushSync();
      const items = target.querySelectorAll<HTMLElement>("[role=menuitem]");
      await press([...items].find((item) => words(item) === "Settings")!);
    };
    await menu();
    expect(location.pathname).toBe("/settings/account");
    expect(history.length).toBe(visits);
    expect([scroller.scrollTop, scrollTo.mock.calls]).toEqual([700, []]);

    // Without the navbar it goes to the list.
    narrow();
    resize();
    await menu();
    expect(location.pathname).toBe("/settings");
  });

  it("leaves the page alone on a click for a new tab", async () => {
    /** Whether a click for a new tab on `link` in `target` was the browser's. */
    const newTab = (target: HTMLElement, link: HTMLElement) => {
      let left = false;
      // Which happy-dom would follow here.
      const stop = (e: Event) => {
        left = !e.defaultPrevented;
        e.preventDefault();
      };
      target.addEventListener("click", stop, { once: true });
      link.dispatchEvent(
        new MouseEvent("click", {
          bubbles: true,
          cancelable: true,
          metaKey: true,
        }),
      );
      flushSync();
      return left;
    };
    const { target, entry, sections, leave } = app("/settings/account");
    expect(newTab(target, entry("Homes"))).toBe(true);
    expect(location.pathname).toBe("/settings/account");
    expect(sections()).toEqual(["Account"]);
    leave();

    narrow();
    const list = app("/settings");
    await until(() => {
      flushSync();
      expect(list.all(".list a")).toHaveLength(3);
    });
    const row = list.target.querySelector<HTMLElement>(".list a")!;
    expect(newTab(list.target, row)).toBe(true);
    expect(location.pathname).toBe("/settings");
  });

  it("keeps what is typed in a section", () => {
    views.settings = settings;
    views.homes = [home("laptop", "Work laptop")];
    const { target, click, fill, set } = page("homes");
    click("Add a memory");
    const memory = `#${memoryBlock("laptop")} textarea`;
    const value = (selector: string) =>
      target.querySelector<HTMLInputElement>(selector)?.value;
    fill(memory, "Drinks tea.");
    set({ section: "account" });
    click("Change password");
    const current = "form.password [autocomplete=current-password]";
    fill(current, "old password");

    set({ section: "homes" });
    expect(value(memory)).toBe("Drinks tea.");
    set({ section: "account" });
    expect(value(current)).toBe("old password");
  });

  it("keeps how a password's change ended meanwhile", () => {
    const { text, click, set } = page("account");
    click("Change password");
    set({ section: "homes" });
    views.passwordChanged = {
      error: { kind: "bad_login", message: "Wrong password" },
    };
    flushSync();
    expect(text()).not.toContain("Wrong password");
    set({ section: "account" });
    expect(text()).toContain("Wrong password");
  });

  it("keeps the warning that a new recovery code may be saved", () => {
    const { target, text, click, set } = page("account");
    click("Replace recovery code");
    const recovery_change = {
      kind: "showing",
      code: "a made-up code",
      error: null,
      maybe_taken: true,
    } as const;
    set({ account: { ...account, recovery_change } });
    target.querySelector("dialog")!.close();
    set({ account });
    const WARNING = "lexe.bot may have saved your new recovery code.";
    expect(text()).toContain(WARNING);
    set({ section: "homes" });
    expect(text()).not.toContain(WARNING);
    set({ section: "account" });
    expect(text()).toContain(WARNING);
  });

  it("opens no dialog in a section's box, which may be hidden", () => {
    const { target, set } = page("homes");
    const changes: Partial<AccountView>[] = [
      {
        email_change: {
          kind: "awaiting_code",
          email: "user@example.com",
          error: null,
        } as AccountView["email_change"],
      },
      { recovery_change: { kind: "stretching" } },
    ];
    for (const change of changes) {
      set({ account: { ...account, ...change } });
      const dialogs = target.querySelectorAll("dialog");
      expect(dialogs).toHaveLength(1);
      expect(dialogs[0].open).toBe(true);
      expect(dialogs[0].closest(".sections")).toBeNull();
    }
  });
});

describe("Settings without the width for its navbar", () => {
  it("lists the sections first, each a link to its page", async () => {
    narrow();
    const { target, all, sections, press } = app("/settings");
    await until(() => {
      flushSync();
      expect(all(".list a")).toEqual(["Account", "Homes", "This device"]);
    });
    views.settings = settings;
    flushSync();
    expect(all(".list a")).toEqual([
      "Account",
      "Agent",
      "Homes",
      "This device",
      "Verification",
    ]);
    expect(sections()).toEqual([]);
    expect(all("main h1")).toEqual(["Settings"]);
    expect(target.querySelector("h1 a")).toBeNull();

    const homes = target.querySelector<HTMLElement>(
      ".list a[href='/settings/homes']",
    )!;
    await press(homes);
    expect(location.pathname).toBe("/settings/homes");
    expect(sections()).toEqual(["Homes"]);
    await focused("homes-title");
  });

  it("links a section's page back to the list", async () => {
    narrow();
    const { target, all, sections, press } = app("/settings/device");
    const back = () => target.querySelector<HTMLElement>("h1 a");
    await until(() => {
      flushSync();
      expect(back()).not.toBeNull();
    });
    expect(words(back())).toBe("Settings");
    expect(sections()).toEqual(["This device"]);

    await press(back()!);
    expect(location.pathname).toBe("/settings");
    await until(() => {
      flushSync();
      expect(all(".list a")).toHaveLength(3);
    });
    // The keyboard goes on from the section left.
    await until(() =>
      expect(document.activeElement).toBe(
        target.querySelector(".list a[href='/settings/device']"),
      ),
    );
  });

  it("shows the version under the list", async () => {
    narrow();
    views.settings = settings;
    const { all } = app("/settings");
    await until(() => {
      flushSync();
      expect(all(".sections .version")).toEqual([settings.version]);
    });
  });

  it("keeps Account, with its way back, once the width goes", async () => {
    const { target, sections, follow } = app("/settings");
    await follow();
    expect(sections()).toEqual(["Account"]);
    narrow();
    resize();
    expect(sections()).toEqual(["Account"]);
    expect(target.querySelector(".list")).toBeNull();
    expect(words(target.querySelector("h1 a"))).toBe("Settings");
  });
});

describe("Settings' page", () => {
  it("has Account's cards in order, then Delete account", () => {
    views.settings = settings;
    const { target, cards } = page("account");
    expect(cards()).toEqual([
      "Account number",
      "Email",
      "Password",
      "Recovery code",
      "About you",
    ]);
    const account = target.querySelector(
      "section[aria-labelledby=account-title]",
    );
    expect(account?.lastElementChild?.getAttribute("aria-label")).toBe(
      "Delete account",
    );
  });

  it("has no card for what there is nothing to say or set of", () => {
    views.settings = settings;
    expect(page("agent").cards()).toContain("While you're away");
    expect(page("device").cards()).toContain("Notifications");

    vi.stubGlobal("Notification", undefined);
    views.settings = { ...settings, deposit: { kind: "no_cloud_home" } };
    expect(page("agent").cards()).toEqual([
      "Model for new chats",
      "Approvals",
      "Memory",
    ]);
    expect(page("device").cards()).toEqual([
      "Appearance",
      "Files kept on this device",
      "Lock and sign out",
    ]);
  });

  it("has five lists of options, each a radio group with one chosen", () => {
    views.settings = settings;
    const { target } = page();
    const groups = [...target.querySelectorAll("fieldset")];
    const lists = groups.map((group) => {
      const radios = [
        ...group.querySelectorAll<HTMLInputElement>("[type=radio]"),
      ];
      const names = new Set(radios.map((radio) => radio.name));
      const title =
        group.querySelector("legend") ??
        target.querySelector(`#${group.getAttribute("aria-labelledby")}`);
      const chosen = radios
        .filter((radio) => radio.checked)
        .map((radio) => radio.closest("label")?.textContent?.trim());
      return [title?.textContent, [...names], radios.length, chosen];
    });
    expect(lists).toEqual([
      ["Time zone", ["tz"], 2, [expect.stringMatching(/^Same as my device/)]],
      ["Before the agent changes things", ["mode"], 2, ["Ask me first"]],
      [settings.send.label, ["send"], 2, ["Ask me first"]],
      ["Appearance", ["theme"], 3, ["System"]],
      ["Files kept on this device", ["file-cache"], 4, ["Up to 100 MB"]],
    ]);
  });

  it("has each place that a link from elsewhere focuses", () => {
    views.settings = settings;
    const disk = { label: "Disk", usage: "", fraction: 0.5, warning: null };
    const laptop = { ...home("laptop", "Work laptop"), disk } as HomeView;
    views.homes = [laptop];
    const targets: [Section, string][] = [
      ["account", ADD_EMAIL],
      ["account", ABOUT_TITLE],
      ["homes", homeTitle(laptop)],
      ["homes", diskRow(laptop)],
      ["homes", memoryBlock(laptop.id)],
      ["verification", "verification-title"],
    ];
    for (const [section, id] of targets) {
      const { leave } = page(section);
      document.getElementById(id)?.focus();
      expect(document.activeElement?.id).toBe(id);
      leave();
    }
  });
});
