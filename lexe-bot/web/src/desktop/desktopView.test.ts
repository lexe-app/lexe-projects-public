// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  DesktopClosed,
  DesktopStep,
  DesktopViewEvent,
  HomeView,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";
import { CLOSE_CODES, type Desktop, type DesktopChannel } from "./channel";
import DesktopView from "./DesktopView.svelte";
import type { Screen } from "./screen";

/** The client's view of a desktop, which tells what the test has it tell. */
class FakeDesktop implements Desktop {
  sent: number[][] = [];
  inputs = 0;
  hidden: boolean[] = [];
  controls: boolean[] = [];
  closed = false;
  freed = false;
  #events: DesktopViewEvent[] = [];
  #waiting: ((event: DesktopViewEvent) => void) | null = null;

  tell(event: DesktopViewEvent) {
    const waiting = this.#waiting;
    this.#waiting = null;
    if (waiting) waiting(event);
    else this.#events.push(event);
  }

  next(): Promise<DesktopViewEvent> {
    const event = this.#events.shift();
    if (event) return Promise.resolve(event);
    return new Promise((resolve) => {
      this.#waiting = resolve;
    });
  }

  send(data: Uint8Array) {
    this.sent.push([...data]);
  }

  input() {
    this.inputs += 1;
  }

  setHidden(hidden: boolean) {
    this.hidden.push(hidden);
  }

  setControl(take: boolean) {
    this.controls.push(take);
  }

  close() {
    this.closed = true;
  }

  free() {
    this.freed = true;
  }
}

/** noVNC's screen over a stream's channel: what it heard, and how it ended. */
class FakeScreen extends EventTarget implements Screen {
  /** Each time it stopped taking keys, which lets go of those held. */
  ungrabs = 0;
  #viewOnly = true;
  focused = 0;
  disconnected = false;
  received: number[][] = [];
  closedWith: number | null = null;

  constructor(readonly channel: DesktopChannel) {
    super();
    channel.onmessage = (e) => this.received.push([...new Uint8Array(e.data)]);
    channel.onclose = (e) => {
      this.closedWith = e.code;
    };
  }

  get viewOnly() {
    return this.#viewOnly;
  }

  set viewOnly(viewOnly: boolean) {
    if (viewOnly && !this.#viewOnly) this.ungrabs += 1;
    this.#viewOnly = viewOnly;
  }

  focus() {
    this.focused += 1;
  }

  disconnect() {
    this.disconnected = true;
  }
}

const cloud: HomeView = {
  id: "cloud",
  name: "Cloud",
  kind: "cloud",
  state: { kind: "online", computer: "ready" },
  selected: true,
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
};

const ready = { kind: "ready", account: {} } as unknown as SessionView;

beforeEach(() => {
  views.session = ready;
  views.homes = [cloud];
});

afterEach(() => {
  vi.useRealTimers();
  views.session = null;
  views.homes = [];
  views.credits = null;
});

const MIN = 60_000;

const WAITS = "Your agent's browser waits while you have control.";
const HINT =
  "What you type goes to the desktop, including Escape. Press " +
  "Ctrl+Alt+Esc to come back here.";
const LAPSED = "Control ended after 2 minutes without input.";

/** Lets the dialog take what the view told. */
async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

/** The dialog over a fake view of the cloud home's desktop. */
function open(opener?: HTMLElement) {
  const desktops: FakeDesktop[] = [];
  const screens: FakeScreen[] = [];
  let closes = 0;
  const shown = render(DesktopView, {
    home: "cloud",
    opener,
    open: async () => {
      const desktop = new FakeDesktop();
      desktops.push(desktop);
      return desktop;
    },
    show: (_target: HTMLElement, channel: DesktopChannel) => {
      const screen = new FakeScreen(channel);
      screens.push(screen);
      return screen;
    },
    onclose: () => {
      closes += 1;
    },
  });
  const dialog = shown.target.querySelector("dialog")!;
  const desktop = () => desktops.at(-1)!;
  /** Has the view tell `event`, and the dialog take it. */
  const tell = async (event: DesktopViewEvent) => {
    desktop().tell(event);
    await settle();
  };
  const step = (step: DesktopStep) => tell({ kind: "step", step });
  const closed = (cause: DesktopClosed, why: string) =>
    tell({ kind: "closed", cause, why });
  const status = () => dialog.querySelector('[role="status"]')?.textContent;
  /** The paragraphs that show, without those that only hold their place. */
  const lines = () => {
    const held = [...dialog.querySelectorAll("p.space, .space p")];
    return [...dialog.querySelectorAll("p")]
      .filter((p) => !held.includes(p))
      .map((p) => p.textContent?.replace(/\s+/g, " ").trim());
  };
  return {
    ...shown,
    dialog,
    desktops,
    desktop,
    screens,
    tell,
    step,
    closed,
    status: () => status()?.trim(),
    lines,
    closes: () => closes,
  };
}

/** The view in control of an open stream, its clock fake from then on. */
async function inControl() {
  vi.useRealTimers();
  const shown = open();
  await settle();
  await shown.step("open");
  vi.useFakeTimers();
  shown.click("Take control");
  /** Lets `ms` pass. */
  const wait = (ms: number) => {
    vi.advanceTimersByTime(ms);
    flushSync();
  };
  return { ...shown, wait };
}

/** The page's Desktop button, unfocused, as Safari leaves a pressed one. */
function desktopButton() {
  return document.body.appendChild(document.createElement("button"));
}

/** Presses Escape: whether the dialog let it close. */
function pressEscape(dialog: HTMLDialogElement) {
  const event = new Event("cancel", { cancelable: true });
  dialog.dispatchEvent(event);
  return !event.defaultPrevented;
}

describe("DesktopView", () => {
  it("says each step on the way, then shows the screen view only", async () => {
    const shown = open();
    await settle();
    expect(shown.lines()).toContain("Desktop");
    expect(shown.lines()).toContain("Cloud");
    // Nothing shows on the way until the view tells its first step.
    expect(shown.text()).not.toContain("…");
    await shown.step("waking");
    expect(shown.text()).toContain("Waking Cloud…");
    expect(shown.status()).toBe("View only");
    // Nothing to control until the desktop shows.
    expect(shown.text()).not.toContain("Take control");

    await shown.step("checking");
    expect(shown.text()).toContain("Checking Cloud's server…");
    await shown.step("connecting");
    expect(shown.text()).toContain("Connecting to the desktop…");
    expect(shown.screens).toEqual([]);

    await shown.step("open");
    expect(shown.text()).not.toContain("Connecting");
    const [screen] = shown.screens;
    expect(screen.viewOnly).toBe(true);
    expect(shown.control("Take control")).toBeDefined();

    // The stream goes both ways through the view.
    await shown.tell({ kind: "data", data: new Uint8Array([1, 2, 3]) });
    expect(screen.received).toEqual([[1, 2, 3]]);
    screen.channel.send(new Uint8Array([4, 5]));
    expect(shown.desktop().sent).toEqual([[4, 5]]);
    expect(shown.desktop().hidden).toEqual([false]);
  });

  it("takes the control, in which Escape goes to the desktop", async () => {
    const shown = open();
    await settle();
    await shown.step("open");
    const [screen] = shown.screens;
    expect(pressEscape(shown.dialog)).toBe(true);
    expect(shown.lines()).not.toContain(WAITS);

    shown.click("Take control");
    expect(screen.viewOnly).toBe(false);
    expect(screen.focused).toBe(1);
    expect(shown.status()).toBe("You have control");
    expect(shown.lines()).toContain(WAITS);
    expect(shown.lines()).toContain(HINT);
    expect(pressEscape(shown.dialog)).toBe(false);
    expect(shown.desktop().controls).toEqual([true]);

    shown.click("Stop controlling");
    expect(screen.viewOnly).toBe(true);
    expect(shown.status()).toBe("View only");
    expect(shown.lines()).not.toContain(WAITS);
    expect(pressEscape(shown.dialog)).toBe(true);
    expect(shown.desktop().controls).toEqual([true, false]);
  });

  it("holds the place of what a state doesn't show", async () => {
    const shown = await inControl();
    const all = [WAITS, HINT, LAPSED];
    /** Which of the lines show, all of them in the page. */
    const showing = () => {
      for (const line of all) {
        expect(shown.target.textContent?.replace(/\s+/g, " ")).toContain(line);
      }
      return all.filter((line) => shown.lines().includes(line));
    };
    /** The look of the control button, named `name`. */
    const button = (name: string) => {
      const { classList } = shown.control(name);
      expect(classList).toContain("sm");
      return classList.contains("secondary") ? "outlined" : "filled";
    };
    /** The words whose width the status and the button hold. */
    const widest = () =>
      [...shown.dialog.querySelectorAll<HTMLElement>("header .sized")].map(
        (e) => e.dataset.widest,
      );
    const held = ["You have control", "Stop controlling"];

    expect(showing()).toEqual([WAITS, HINT]);
    expect(button("Stop controlling")).toBe("filled");
    expect(widest()).toEqual(held);
    shown.wait(2 * MIN);
    expect(showing()).toEqual([LAPSED]);
    expect(button("Take control")).toBe("outlined");
    expect(widest()).toEqual(held);
    shown.click("Take control");
    shown.click("Stop controlling");
    expect(showing()).toEqual([]);
  });

  it("in control, brings the focus to the head on the leave keys", async () => {
    const shown = await inControl();
    const [screen] = shown.screens;
    const target = shown.dialog.querySelector(".screen")!;
    let heard = 0;
    target.addEventListener("keydown", () => {
      heard += 1;
    });
    /** Presses `key` on the screen: whether the page kept it from noVNC. */
    const press = (key: KeyboardEventInit) => {
      const event = new KeyboardEvent("keydown", {
        bubbles: true,
        cancelable: true,
        ...key,
      });
      target.dispatchEvent(event);
      return event.defaultPrevented;
    };
    const leave = { key: "Escape", ctrlKey: true, altKey: true };

    expect(press({ key: "Escape" })).toBe(false);
    expect(heard).toBe(1);
    expect(press(leave)).toBe(true);
    expect(heard).toBe(1);
    // noVNC let go of Ctrl and Alt, and still takes the keys.
    expect(screen.ungrabs).toBe(1);
    expect(screen.viewOnly).toBe(false);
    expect(document.activeElement).toBe(shown.control("Stop controlling"));
    expect(shown.status()).toBe("You have control");

    // View only, the keys are the page's.
    shown.click("Stop controlling");
    expect(press(leave)).toBe(false);
    expect(heard).toBe(2);
  });

  it("shows the person's own pointer view only, also once control ends", async () => {
    const shown = open();
    await settle();
    await shown.step("open");
    const screen = shown.dialog.querySelector(".screen")!;
    expect(screen.classList).toContain("view-only");
    shown.click("Take control");
    expect(screen.classList).not.toContain("view-only");
    shown.click("Stop controlling");
    expect(screen.classList).toContain("view-only");
  });

  it("gives control back after 2 minutes without input", async () => {
    const shown = await inControl();
    shown.wait(2 * MIN - 1);
    expect(shown.status()).toBe("You have control");

    shown.wait(1);
    expect(shown.status()).toBe("View only");
    expect(shown.desktop().controls).toEqual([true, false]);
    expect(shown.screens[0].viewOnly).toBe(true);
    expect(shown.lines()).toContain(LAPSED);
    expect(pressEscape(shown.dialog)).toBe(true);

    shown.click("Take control");
    expect(shown.status()).toBe("You have control");
    expect(shown.lines()).not.toContain(LAPSED);
  });

  it("keeps control 2 minutes past each input", async () => {
    const shown = await inControl();
    shown.wait(2 * MIN - 1000);
    shown.dialog.dispatchEvent(
      new KeyboardEvent("keydown", { key: "a", bubbles: true }),
    );
    shown.wait(2 * MIN - 1);
    expect(shown.status()).toBe("You have control");
    expect(shown.desktop().controls).toEqual([true]);

    shown.wait(1);
    expect(shown.status()).toBe("View only");
  });

  it("leaves no wait for input once control ends otherwise", async () => {
    for (const end of ["stop", "close", "closed"]) {
      const shown = await inControl();
      shown.wait(MIN);
      if (end === "stop") {
        shown.click("Stop controlling");
      } else if (end === "close") {
        shown.dialog.close();
      } else {
        shown.desktop().tell({ kind: "closed", cause: "slept", why: "Slept." });
        // The dialog takes it a few ticks on, which the fake clock leaves be.
        for (let i = 0; i < 5; i++) await Promise.resolve();
        flushSync();
        expect(shown.status()).toBe("Closed");
      }
      expect(vi.getTimerCount()).toBe(0);
      const told = [...shown.desktop().controls];
      shown.wait(2 * MIN);
      expect(shown.desktop().controls).toEqual(told);
      expect(shown.lines()).not.toContain(LAPSED);
    }
  });

  it("reports input anywhere in the dialog, also view only", async () => {
    const shown = open();
    await settle();
    await shown.step("open");
    const header = shown.dialog.querySelector("header")!;
    header.dispatchEvent(new PointerEvent("pointermove", { bubbles: true }));
    shown.dialog.dispatchEvent(
      new KeyboardEvent("keydown", { key: "a", bubbles: true }),
    );
    expect(shown.desktop().inputs).toBe(2);
  });

  it("lets a dropped stream go and shows the next, as it was", async () => {
    const shown = open();
    await settle();
    await shown.step("open");
    shown.click("Take control");
    const [first] = shown.screens;

    await shown.step("reconnecting");
    expect(first.disconnected).toBe(true);
    expect(first.closedWith).toBe(CLOSE_CODES.dropped);
    expect(shown.text()).toContain("Reconnecting to the desktop…");

    await shown.step("open");
    const [, second] = shown.screens;
    expect(second.viewOnly).toBe(false);
    expect(second.focused).toBe(1);
    await shown.tell({ kind: "data", data: new Uint8Array([7]) });
    expect(second.received).toEqual([[7]]);
    expect(first.received).toEqual([]);
  });

  it("offers to wake a desktop that went to sleep", async () => {
    const shown = open();
    await settle();
    await shown.step("open");
    await shown.closed("slept", "The desktop went to sleep.");
    expect(shown.screens[0].closedWith).toBe(CLOSE_CODES.dropped);
    expect(shown.lines()).toContain("The desktop went to sleep.");
    expect(shown.status()).toBe("Closed");
    expect(document.activeElement?.textContent?.trim()).toBe("Wake Cloud");

    shown.click("Wake Cloud");
    await settle();
    expect(shown.desktops[0].freed).toBe(true);
    expect(shown.desktops).toHaveLength(2);
    expect(shown.text()).not.toContain("went to sleep");
    await shown.step("waking");
    expect(shown.text()).toContain("Waking Cloud…");
  });

  it("says why no wake can help the home, as its row does", async () => {
    views.homes = [{ ...cloud, state: { kind: "asleep" } }];
    views.credits = creditsView("below_zero");
    const shown = open(desktopButton());
    await settle();
    await shown.closed("cannot_wake", "The desktop can't wake now.");
    expect(shown.text()).not.toContain("…");
    // What could not happen, then why, in the row's words.
    const lines = shown.lines();
    const said = lines.indexOf("The desktop can't wake now.");
    expect(said).toBeGreaterThanOrEqual(0);
    expect(lines[said + 1]).toBe("Credit below zero");
    expect(shown.text()).not.toContain("Wake Cloud");
    expect(shown.status()).toBe("Closed");

    // Its way out goes to the credit page, closing the view.
    shown.click("See your credit");
    await settle();
    expect(location.pathname).toBe("/credits");
    expect(shown.dialog.open).toBe(false);
    expect(shown.closes()).toBe(1);
  });

  it("offers no way out where the row's would make a computer", async () => {
    const next = "when_used";
    const state = { kind: "no_computer", deleted_at: 0, next } as const;
    views.homes = [{ ...cloud, state }];
    views.credits = creditsView(null);
    const shown = open();
    await settle();
    await shown.closed("cannot_wake", "The desktop can't wake now.");
    expect(shown.lines()).toContain("The desktop can't wake now.");
    expect(shown.lines()).toContain("No computer");
    expect(shown.lines()).toContain("Gets a new computer when you write");
    const controls = shown.dialog.querySelectorAll(".over button, .over a");
    expect(controls).toHaveLength(0);
  });

  for (const [cause, offered] of [
    ["without_computer", ["See the plan"]],
    // While its next wake starts the computer, there is nothing to do.
    ["computer_at_next_wake", []],
  ] as const) {
    it(`says quietly that Cloud runs without its computer: ${cause}`, async () => {
      const shown = open();
      await settle();
      await shown.closed(cause, "No desktop.");
      expect(shown.lines()).toContain("No desktop.");
      const over = shown.dialog.querySelector(".over")!;
      expect(over.querySelector(".callout.quiet")).not.toBeNull();
      const controls = [...over.querySelectorAll("button, a")];
      expect(controls.map((c) => c.textContent?.trim())).toEqual(offered);
    });
  }

  it("ends a tampered stream for good", async () => {
    const shown = open();
    await settle();
    await shown.step("open");
    const why = "A message from the host failed to verify.";
    await shown.closed("tampered", why);
    expect(shown.screens[0].closedWith).toBe(CLOSE_CODES.tampered);
    expect(shown.lines()).toContain(why);
    expect(shown.text()).not.toContain("Wake Cloud");
    expect(shown.text()).not.toContain("Take control");
  });

  it("closes the view when noVNC can't show the stream", async () => {
    const shown = open();
    await settle();
    await shown.step("open");
    shown.screens[0].dispatchEvent(new Event("disconnect"));
    flushSync();
    expect(shown.desktop().closed).toBe(true);
    await shown.closed("person", "Closed.");
    expect(shown.lines()).toContain("The desktop's screen couldn't be shown.");
    expect(shown.screens[0].disconnected).toBe(false);
  });

  it("holds the view while the tab is hidden", async () => {
    const shown = open();
    await settle();
    Object.defineProperty(document, "hidden", {
      configurable: true,
      value: true,
    });
    document.dispatchEvent(new Event("visibilitychange"));
    Object.defineProperty(document, "hidden", {
      configurable: true,
      value: false,
    });
    document.dispatchEvent(new Event("visibilitychange"));
    expect(shown.desktop().hidden).toEqual([false, true, false]);
  });

  it("closes the view on Close and on Back", async () => {
    for (const leave of ["close", "back"]) {
      const shown = open();
      await settle();
      await shown.step("open");
      if (leave === "close") {
        shown.dialog
          .querySelector<HTMLElement>('[aria-label="Close"]')!
          .click();
      } else {
        window.dispatchEvent(new PopStateEvent("popstate"));
      }
      await settle();
      expect(shown.desktop().closed).toBe(true);
      expect(shown.desktop().freed).toBe(true);
      expect(shown.screens[0].closedWith).toBe(CLOSE_CODES.closed);
      expect(shown.closes()).toBe(1);
    }
  });

  it("gives the focus back to the control that opened it", async () => {
    const opener = desktopButton();
    const shown = open(opener);
    await settle();
    expect(pressEscape(shown.dialog)).toBe(true);
    shown.dialog.close();
    await settle();
    expect(shown.closes()).toBe(1);
    expect(document.activeElement).toBe(opener);
  });

  it("closes by itself as the account locks or signs out", async () => {
    const left: SessionView[] = [
      { kind: "locked", account: "1234 567 894", error: null } as SessionView,
      { kind: "signed_out", error: null } as SessionView,
    ];
    for (const session of left) {
      views.session = ready;
      const shown = open();
      await settle();
      await shown.step("open");

      views.session = session;
      flushSync();
      await settle();
      expect(shown.dialog.open).toBe(false);
      expect(shown.closes()).toBe(1);
      expect(shown.desktop().closed).toBe(true);
      expect(shown.desktop().freed).toBe(true);
    }
  });
});
