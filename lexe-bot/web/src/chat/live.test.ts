// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  BlockContent,
  ChatView,
  HomeView,
  LiveInput,
  LiveViewEvent,
  LiveViewState,
  SessionView,
  ToolStatus,
} from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { creditsView } from "../test/credits";
import { render } from "../test/mount.svelte";
import HandOverCard from "./HandOverCard.svelte";
import LiveView from "./LiveView.svelte";
import {
  inputKeys,
  keyInput,
  type Live,
  leaves,
  liveButton,
  NO_ZOOM,
  pagePoint,
  pastes,
  pinch,
  pinched,
  press,
  tap,
  waitWords,
  wheelDelta,
} from "./live";
import ToolCall from "./ToolCall.svelte";

const PAGE = { width: 1280, height: 800 };

const shop: ChatView = {
  id: "c",
  home: "h",
  title: "A mug from the shop",
  model: null,
  run: "idle",
  model_quiet: false,
  cost: null,
  waiting_since: null,
  pending: false,
  held: true,
  browser: false,
  bot: null,
  level: null,
};

const ready = { kind: "ready", account: {} } as unknown as SessionView;

beforeEach(() => {
  views.session = ready;
});

afterEach(() => {
  views.session = null;
  views.chat = null;
  views.homes = [];
  vi.restoreAllMocks();
});

describe("the point under a pointer", () => {
  it("is the viewport's, at two sizes of the frame", () => {
    const large = { left: 100, top: 50, width: 640, height: 400 };
    expect(pagePoint(large, PAGE, 420, 250)).toEqual({ x: 640, y: 400 });
    const small = { left: 10, top: 20, width: 320, height: 200 };
    expect(pagePoint(small, PAGE, 170, 120)).toEqual({ x: 640, y: 400 });
    expect(pagePoint(small, PAGE, 10, 20)).toEqual({ x: 0, y: 0 });
  });

  it("is the viewport's when zoomed, and stays inside it", () => {
    // Zoomed 2× about the frame's middle: the middle stays the middle.
    const zoom = pinched(
      NO_ZOOM,
      pinch({ x: 270, y: 200 }, { x: 370, y: 200 }),
      pinch({ x: 220, y: 200 }, { x: 420, y: 200 }),
      { width: 640, height: 400 },
    );
    expect(zoom).toEqual({ scale: 2, x: -320, y: -200 });
    const rect = { left: zoom.x, top: zoom.y, width: 1280, height: 800 };
    expect(pagePoint(rect, PAGE, 320, 200)).toEqual({ x: 640, y: 400 });
    expect(pagePoint(rect, PAGE, 0, 0)).toEqual({ x: 320, y: 200 });
    expect(pagePoint(rect, PAGE, 9999, -9999)).toEqual({ x: 1279, y: 0 });
  });
});

describe("the view's zoom", () => {
  const box = { width: 640, height: 400 };
  const at = (x: number, y: number, apart = 1) => ({ mid: { x, y }, apart });

  it("grows as two fingers part, from 1 to 4 times", () => {
    expect(pinched(NO_ZOOM, at(0, 0, 100), at(0, 0, 1000), box).scale).toBe(4);
    expect(pinched(NO_ZOOM, at(0, 0, 100), at(0, 0, 50), box)).toEqual(NO_ZOOM);
  });

  it("moves with one finger, the frame always covering the box", () => {
    const zoom = { scale: 2, x: -320, y: -200 };
    expect(pinched(zoom, at(300, 200), at(400, 150), box)).toEqual({
      scale: 2,
      x: -220,
      y: -250,
    });
    expect(pinched(zoom, at(0, 0), at(5000, -5000), box)).toEqual({
      scale: 2,
      x: 0,
      y: -400,
    });
    expect(pinched(NO_ZOOM, at(0, 0), at(50, 50), box)).toEqual(NO_ZOOM);
  });
});

describe("the person's input", () => {
  it("counts clicks in a row of one button, close in time and place", () => {
    const first = press(null, 1000, { x: 5, y: 5 }, "left");
    const second = press(first, 1200, { x: 7, y: 4 }, "left");
    expect([first.clicks, second.clicks]).toEqual([1, 2]);
    expect(press(second, 1300, { x: 7, y: 4 }, "right").clicks).toBe(1);
    expect(press(second, 1800, { x: 7, y: 4 }, "left").clicks).toBe(1);
    expect(press(second, 1300, { x: 20, y: 4 }, "left").clicks).toBe(1);
    expect([0, 1, 2, 3].map(liveButton)).toEqual([
      "left",
      "middle",
      "right",
      null,
    ]);
  });

  it("turns the wheel in CSS pixels, of lines and pages", () => {
    const turn = (deltaMode: number) =>
      wheelDelta({ deltaX: 1, deltaY: -2, deltaMode }, 800);
    expect([turn(0), turn(1), turn(2)]).toEqual([
      { x: 1, y: -2 },
      { x: 16, y: -32 },
      { x: 800, y: -1600 },
    ]);
  });

  it("sends keys as the browser names them, but none mid-composition", () => {
    const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", init);
    expect(
      keyInput(key({ key: "A", code: "KeyA", shiftKey: true }), "down"),
    ).toEqual({
      kind: "key",
      act: "down",
      key: "A",
      code: "KeyA",
      ctrl: false,
      shift: true,
      alt: false,
      meta: false,
    });
    expect(keyInput(key({ key: "a", isComposing: true }), "down")).toBeNull();
    expect(keyInput(key({ key: "Process" }), "down")).toBeNull();
    expect(keyInput(key({ key: "Unidentified" }), "up")).toBeNull();
  });

  it("leaves the page on Ctrl+Alt+Esc, and pastes on Ctrl+V or Cmd+V", () => {
    const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", init);
    const esc = { key: "Escape", code: "Escape" };
    expect(leaves(key({ ...esc, ctrlKey: true, altKey: true }))).toBe(true);
    expect(leaves(key(esc))).toBe(false);
    expect(leaves(key({ ...esc, ctrlKey: true }))).toBe(false);
    const v = { key: "v", code: "KeyV" };
    expect(pastes(key({ ...v, ctrlKey: true }))).toBe(true);
    expect(pastes(key({ ...v, metaKey: true }))).toBe(true);
    expect(pastes(key({ ...v, ctrlKey: true, altKey: true }))).toBe(false);
    expect(pastes(key(v))).toBe(false);
  });

  it("takes a phone keyboard's backspace and enter as keys", () => {
    const keys = (inputType: string) =>
      inputKeys(inputType)?.map((e) => e.kind === "key" && [e.act, e.key]);
    expect(keys("deleteContentBackward")).toEqual([
      ["down", "Backspace"],
      ["up", "Backspace"],
    ]);
    expect(keys("insertParagraph")).toEqual([
      ["down", "Enter"],
      ["up", "Enter"],
    ]);
    expect(keys("insertText")).toBeUndefined();
  });

  it("taps as a left click", () => {
    expect(tap({ x: 3, y: 4 })).toEqual(
      ["move", "down", "up"].map((act) => ({
        kind: "pointer",
        act,
        x: 3,
        y: 4,
        button: "left",
        clicks: 1,
      })),
    );
  });
});

describe("the wait before the first frame", () => {
  const home = (state: HomeView["state"]) =>
    ({ name: "Cloud", kind: "cloud", state }) as HomeView;

  it("is the home's waking, then the browser's opening", () => {
    expect(waitWords(home({ kind: "asleep" }), null)).toBe(
      "Cloud is waking. The browser shows once Cloud is awake.",
    );
    expect(waitWords(home({ kind: "waking", step: "starting" }), null)).toBe(
      "Cloud is waking. The browser shows once Cloud is awake.",
    );
    expect(waitWords(home({ kind: "online", computer: "ready" }), null)).toBe(
      "Opening the browser…",
    );
    expect(waitWords(home({ kind: "asleep" }), creditsView("lapsed"))).toBe(
      "Cloud is asleep. Out: lapsed.",
    );
  });
});

/** A view of the tab whose events the test tells, and what it was asked. */
function scripted() {
  const told: LiveViewEvent[] = [];
  const waiting: ((event: LiveViewEvent) => void)[] = [];
  const sent: LiveInput[][] = [];
  const calls: string[] = [];
  const live: Live = {
    next: () =>
      new Promise((resolve) => {
        const event = told.shift();
        if (event) resolve(event);
        else waiting.push(resolve);
      }),
    takeControl: vi.fn(async () => {
      calls.push("take");
    }),
    giveBack: vi.fn(async () => {
      calls.push("give back");
    }),
    input: (events) => {
      sent.push(events);
    },
    setHidden: (hidden) => calls.push(`hidden ${hidden}`),
    goOn: () => calls.push("go on"),
    resize: () => {},
    close: () => calls.push("close"),
    free: () => calls.push("free"),
  };
  const tell = async (event: LiveViewEvent) => {
    const resolve = waiting.shift();
    if (resolve) resolve(event);
    else told.push(event);
    // The view draws a frame once decoded, a few ticks on.
    for (let i = 0; i < 10; i++) await Promise.resolve();
    flushSync();
  };
  return { live, tell, sent, calls };
}

const state = (change: Partial<LiveViewState> = {}): LiveViewState => ({
  host: "shop.example",
  title: "Sign in · Shop",
  control: "none",
  waiting: false,
  ...change,
});

const frame = (view: LiveViewState): LiveViewEvent => ({
  kind: "frame",
  data: new Uint8Array([0xff, 0xd8, 0xff, 0xd9]),
  ...PAGE,
  view,
});

/** The view open on a scripted tab, as `control` asks. */
async function opened(control = false) {
  const script = scripted();
  const onclose = vi.fn();
  const open = vi.fn(async () => script.live);
  const shown = render(LiveView, {
    chat: "c",
    home: "h",
    control,
    open,
    onclose,
  });
  await script.tell({ kind: "state", view: state() });
  const dialog = shown.target.querySelector("dialog")!;
  const img = () => dialog.querySelector("img");
  /** The frame drawn at 640 by 400 at the page's top-left. */
  const drawn = () => {
    const rect = { left: 0, top: 0, width: 640, height: 400 } as DOMRect;
    vi.spyOn(img()!, "getBoundingClientRect").mockReturnValue(rect);
  };
  return { ...script, ...shown, dialog, img, drawn, open, onclose };
}

const pointer = (
  type: string,
  init: PointerEventInit & { pointerType: string },
) => new PointerEvent(type, { bubbles: true, cancelable: true, ...init });

describe("the live view", () => {
  it("watches: names the page, draws each frame, and sends nothing", async () => {
    const { tell, text, img, dialog, sent, drawn, open } = await opened();
    expect(open).toHaveBeenCalledWith("c", expect.any(Number));
    expect(dialog.getAttribute("aria-label")).toBe("Your agent's browser");
    expect(text()).toContain("Opening the browser…");

    const revoked = vi.spyOn(URL, "revokeObjectURL");
    await tell(frame(state()));
    const first = img()?.getAttribute("src");
    expect(first).toMatch(/^blob:/);
    expect(text()).toContain("Sign in · Shop");
    expect(text()).toContain("shop.example");
    expect(dialog.querySelector("[role=status]")?.textContent?.trim()).toBe(
      "Watching",
    );
    await tell(frame(state()));
    expect(img()?.getAttribute("src")).not.toBe(first);
    expect(revoked).toHaveBeenCalledWith(first);

    drawn();
    const box = img()!.parentElement!;
    box.dispatchEvent(
      pointer("pointerdown", { pointerType: "mouse", clientX: 5, clientY: 5 }),
    );
    expect(sent).toEqual([[]]);
    expect(dialog.querySelector("textarea")).toBeNull();
  });

  it("in control, sends the mouse, the wheel, keys and a paste", async () => {
    const { tell, control, click, calls, sent, drawn, img, dialog, text } =
      await opened();
    await tell(frame(state()));
    click("Take control");
    await tell({ kind: "state", view: state({ control: "mine" }) });
    expect(calls).toContain("take");
    expect(text()).toContain("You have control");
    expect(text()).toContain("Press Ctrl+Alt+Esc to come back here.");
    control("Give back control");

    drawn();
    const box = img()!.parentElement!;
    const at = { clientX: 320, clientY: 200, pointerType: "mouse" };
    box.dispatchEvent(pointer("pointerdown", { ...at, button: 0 }));
    box.dispatchEvent(pointer("pointerup", { ...at, button: 0 }));
    box.dispatchEvent(pointer("pointerdown", { ...at, button: 0 }));
    box.dispatchEvent(pointer("pointerup", { ...at, button: 0 }));
    box.dispatchEvent(
      pointer("pointermove", { ...at, clientX: 0, clientY: 400 }),
    );
    // happy-dom's wheel events have no point of their own.
    const wheel = new WheelEvent("wheel", { deltaY: 3, deltaMode: 1 });
    Object.defineProperties(wheel, {
      clientX: { value: at.clientX },
      clientY: { value: at.clientY },
    });
    box.dispatchEvent(wheel);
    const point = { x: 640, y: 400 };
    const click1 = { ...point, button: "left", clicks: 1 };
    const click2 = { ...click1, clicks: 2 };
    expect(sent.splice(0)).toEqual([
      [{ kind: "pointer", act: "down", ...click1 }],
      [{ kind: "pointer", act: "up", ...click1 }],
      [{ kind: "pointer", act: "down", ...click2 }],
      [{ kind: "pointer", act: "up", ...click2 }],
      [
        {
          kind: "pointer",
          act: "move",
          x: 0,
          y: 799,
          button: "left",
          clicks: 0,
        },
      ],
      [{ kind: "wheel", ...point, dx: 0, dy: 48 }],
    ]);

    const keys = dialog.querySelector("textarea")!;
    expect(document.activeElement).toBe(keys);
    const key = (type: string, init: KeyboardEventInit) =>
      keys.dispatchEvent(
        new KeyboardEvent(type, { bubbles: true, cancelable: true, ...init }),
      );
    key("keydown", { key: "a", code: "KeyA" });
    key("keyup", { key: "a", code: "KeyA" });
    key("keydown", { key: "Escape", code: "Escape" });
    key("keyup", { key: "Escape", code: "Escape" });
    key("keydown", { key: "v", code: "KeyV", ctrlKey: true });
    const paste = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(paste, "clipboardData", {
      value: { getData: () => "hunter2" },
    });
    keys.dispatchEvent(paste);
    // happy-dom has no CompositionEvent.
    const composed = new Event("compositionend", { bubbles: true });
    Object.defineProperty(composed, "data", { value: "日本" });
    keys.dispatchEvent(composed);
    expect(paste.defaultPrevented).toBe(true);
    const keyed = (act: string, key: string, code: string) => ({
      kind: "key",
      act,
      key,
      code,
      ctrl: false,
      shift: false,
      alt: false,
      meta: false,
    });
    expect(sent.splice(0)).toEqual([
      [keyed("down", "a", "KeyA")],
      [keyed("up", "a", "KeyA")],
      [keyed("down", "Escape", "Escape")],
      [keyed("up", "Escape", "Escape")],
      [{ kind: "text", text: "hunter2" }],
      [{ kind: "text", text: "日本" }],
    ]);
    expect(dialog.open).toBe(true);

    // A key held as the page loses the focus is let go of; Ctrl+Alt+Esc
    // brings the focus to the head and sends nothing.
    key("keydown", { key: "Shift", code: "ShiftLeft", shiftKey: true });
    key("keydown", {
      key: "Escape",
      code: "Escape",
      ctrlKey: true,
      altKey: true,
    });
    flushSync();
    expect(document.activeElement).toBe(control("Give back control"));
    expect(sent.splice(0)).toEqual([
      [{ ...keyed("down", "Shift", "ShiftLeft"), shift: true }],
      [{ ...keyed("up", "Shift", "ShiftLeft"), shift: true }],
    ]);

    click("Give back control");
    await tell({ kind: "state", view: state() });
    expect(calls).toContain("give back");
    expect(text()).toContain("Watching");
  });

  it("in control, by touch: a tap clicks, one finger scrolls, two zoom", async () => {
    const { tell, sent, drawn, img, text } = await opened(true);
    await tell(frame(state()));
    await tell({ kind: "state", view: state({ control: "mine" }) });
    expect(text()).toContain("Keyboard");
    drawn();
    const box = img()!.parentElement!;
    const finger = (type: string, id: number, x: number, y: number) =>
      box.dispatchEvent(
        pointer(type, {
          pointerType: "touch",
          pointerId: id,
          clientX: x,
          clientY: y,
        }),
      );
    finger("pointerdown", 1, 320, 200);
    finger("pointerup", 1, 320, 200);
    expect(sent.splice(0)).toEqual([[], tap({ x: 640, y: 400 })]);

    // The finger moves up 20 pixels of a frame drawn at half size, so the
    // page scrolls down 40.
    finger("pointerdown", 1, 320, 200);
    finger("pointermove", 1, 320, 190);
    finger("pointermove", 1, 320, 180);
    finger("pointerup", 1, 320, 180);
    const wheel = (dy: number) => ({
      kind: "wheel",
      x: 640,
      y: 400,
      dx: 0,
      dy,
    });
    expect(sent.splice(0)).toEqual([[], [wheel(20)], [wheel(20)]]);

    finger("pointerdown", 1, 300, 200);
    finger("pointerdown", 2, 340, 200);
    finger("pointermove", 1, 200, 200);
    finger("pointermove", 2, 440, 200);
    finger("pointerup", 1, 200, 200);
    finger("pointerup", 2, 440, 200);
    expect(sent.splice(0)).toEqual([[], []]);
  });

  it("watching, by touch: one finger moves the view, and sends nothing", async () => {
    const { tell, sent, drawn, img } = await opened();
    await tell(frame(state()));
    drawn();
    const box = img()!.parentElement!;
    const finger = (type: string, x: number) =>
      box.dispatchEvent(
        pointer(type, {
          pointerType: "touch",
          pointerId: 1,
          clientX: x,
          clientY: 9,
        }),
      );
    finger("pointerdown", 100);
    finger("pointermove", 200);
    finger("pointerup", 200);
    finger("pointerdown", 100);
    finger("pointerup", 100);
    expect(sent).toEqual([[], []]);
  });

  it("opened in control, takes it once the tab shows", async () => {
    const { calls, tell } = await opened(true);
    expect(calls).toEqual(["hidden false", "take"]);
    await tell(frame(state({ control: "mine" })));
    expect(calls.filter((c) => c === "take")).toHaveLength(1);
  });

  it("says a refusal in the home's words", async () => {
    const { live, tell, click, dialog } = await opened();
    await tell(frame(state({ control: "other" })));
    expect(dialog.querySelector("[role=status]")?.textContent?.trim()).toBe(
      "Another device has control",
    );
    vi.mocked(live.takeControl).mockRejectedValueOnce({
      message: "This computer refused.",
    });
    click("Take control");
    await tell({ kind: "state", view: state({ control: "other" }) });
    expect(dialog.querySelector("[role=alert]")?.textContent).toBe(
      "This computer refused.",
    );
  });

  it("says the agent waits for the browser", async () => {
    const { tell, text } = await opened();
    await tell(frame(state({ control: "mine", waiting: true })));
    expect(text()).toContain(
      "Your agent is waiting for you to give back the browser.",
    );
  });

  it("pauses until Go on, and says why it closed", async () => {
    const { tell, text, click, calls, control } = await opened();
    await tell(frame(state()));
    await tell({ kind: "paused" });
    expect(text()).toContain("Paused");
    expect(control("Take control")).toHaveProperty("disabled", true);
    expect(document.activeElement).toBe(control("Resume"));
    click("Resume");
    expect(calls).toContain("go on");
    expect(text()).not.toContain("Resume");

    await tell({ kind: "closed", why: "This computer didn't answer." });
    expect(text()).toContain("This computer didn't answer.");
    expect(text()).toContain("Closed");
  });

  it("tells the view when it is hidden", async () => {
    const { calls } = await opened();
    Object.defineProperty(document, "hidden", {
      value: true,
      configurable: true,
    });
    document.dispatchEvent(new Event("visibilitychange"));
    expect(calls).toEqual(["hidden false", "hidden true"]);
    Reflect.deleteProperty(document, "hidden");
  });

  it("closes the view as it closes", async () => {
    const { calls, onclose, tell, dialog } = await opened();
    await tell(frame(state()));
    const revoked = vi.spyOn(URL, "revokeObjectURL");
    const src = dialog.querySelector("img")?.getAttribute("src");
    dialog.querySelector<HTMLButtonElement>("[aria-label=Close]")?.click();
    expect(calls.slice(-2)).toEqual(["close", "free"]);
    expect(revoked).toHaveBeenCalledWith(src);
    expect(onclose).toHaveBeenCalledOnce();
  });

  it("closes by itself as the account locks or signs out", async () => {
    const left: SessionView[] = [
      { kind: "locked", account: "1234 567 894", error: null } as SessionView,
      { kind: "signed_out", error: null } as SessionView,
    ];
    for (const session of left) {
      views.session = ready;
      const { calls, onclose, tell, dialog } = await opened();
      await tell(frame(state()));

      views.session = session;
      flushSync();
      expect(dialog.open).toBe(false);
      expect(calls.slice(-2)).toEqual(["close", "free"]);
      expect(onclose).toHaveBeenCalledOnce();
    }
  });
});

describe("a browser call's card", () => {
  const call = (name: string, watch: boolean, status: ToolStatus) => {
    views.chat = shop;
    const content: Extract<BlockContent, { kind: "tool_call" }> = {
      kind: "tool_call",
      node: "n",
      name,
      title: { action: name, detail: null },
      repeats: null,
      input: "{}",
      status,
      exit_code: null,
      working_since: null,
      output: [],
      effects: [],
      watch,
      branches: null,
    };
    return render(ToolCall, { key: "k", chat: "c", content });
  };

  it("offers to watch the tab while it works, when the core says so", () => {
    for (const status of ["writing", "running"] as const) {
      expect(call("browser_open", true, status).control("Watch")).toBeTruthy();
    }
    // Otherwise the header's "Browser" opens the same view.
    for (const status of ["waiting", "denied", "done", "failed"] as const) {
      expect(() =>
        call("browser_open", true, status).control("Watch"),
      ).toThrow();
    }
    expect(() =>
      call("read_file", false, "running").control("Watch"),
    ).toThrow();
  });
});

describe("the hand-over card", () => {
  type HandOver = Extract<BlockContent, { kind: "hand_over" }>;
  const card = (state: HandOver["state"], running = false) => {
    views.chat = shop;
    const content: HandOver = {
      kind: "hand_over",
      call: "n",
      task: "Sign in to shop.example",
      answers: ["Done", "I couldn't"],
      state,
    };
    return render(HandOverCard, { chat: "c", content, running });
  };

  it("shows the task, opens the browser, and sends an answer once", () => {
    const { text, control } = card({ kind: "waiting" });
    expect(text()).toContain("Sign in to shop.example");
    expect(control("Open the browser")).toBeTruthy();
    const done = control("Done") as HTMLButtonElement;
    expect(done.disabled).toBe(false);
    done.click();
    done.click();
    flushSync();
    expect(done.disabled).toBe(true);
    expect((control("I couldn't") as HTMLButtonElement).disabled).toBe(true);
  });

  it("reads as answered once a message follows", () => {
    const { text, control } = card({ kind: "answered", picked: 1 });
    expect(() => control("Open the browser")).toThrow();
    expect(control("I couldn't").getAttribute("aria-pressed")).toBe("true");
    expect(control("Done").getAttribute("aria-pressed")).toBe("false");
    expect(text()).toContain("Sign in to shop.example");
  });

  it("waits while a turn runs", () => {
    const { control } = card({ kind: "waiting" }, true);
    expect((control("Done") as HTMLButtonElement).disabled).toBe(true);
  });
});
