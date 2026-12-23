// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });

let unmountComposer = () => {};
afterEach(() => {
  unmountComposer();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

/** A new chat's composer on the fake, its box, and typing in it. */
async function mountComposer() {
  vi.resetModules();
  const { views } = await startFake("signed_in");
  // The composer, after the fake, so that both use the same Svelte and
  // views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Composer = (await import("./Composer.svelte")).default;
  await until(() => expect(views.homes.length).toBeGreaterThan(0));
  const target = document.body.appendChild(document.createElement("div"));
  const shown = mount(Composer, { target, props: { chat: null } });
  unmountComposer = () => unmount(shown);
  flushSync();
  const box = target.querySelector("textarea")!;
  const type = (value: string) => {
    box.value = value;
    box.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  return { views, flushSync, box, type };
}

describe("the composer's box, on the fake", () => {
  it("measures a rewrapped draft again even after reaching the height cap", {
    timeout: 30_000,
  }, async () => {
    let resized: (entries: { target: Element }[]) => void;
    vi.stubGlobal(
      "ResizeObserver",
      class {
        constructor(tell: typeof resized) {
          resized = tell;
        }
        observe() {}
        unobserve() {}
        disconnect() {}
      },
    );
    const { box, type, flushSync } = await mountComposer();
    let width = 600;
    const measure = vi.fn(() => (width === 600 ? 120 : 260));
    Object.defineProperties(box, {
      offsetWidth: { get: () => width },
      scrollHeight: { get: measure },
      clientHeight: { get: () => Math.min(parseFloat(box.style.height), 200) },
    });
    function resize(to: number) {
      width = to;
      resized([{ target: box }]);
      flushSync();
    }
    type("A draft that wraps. ".repeat(20));
    box.focus();
    box.setSelectionRange(12, 32);
    resize(300);
    expect(box.style.height).toBe("260px");
    resize(600);
    expect(box.style.height).toBe("120px");
    measure.mockClear();
    resize(600);
    expect(measure).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(box);
    expect([box.selectionStart, box.selectionEnd]).toEqual([12, 32]);
  });

  it("grows to its tallest, then measures longer text no more", {
    timeout: 30_000,
  }, async () => {
    const { box, type } = await mountComposer();
    // A line is 20px, and the CSS max-height 200px.
    let measured = 0;
    Object.defineProperties(box, {
      scrollHeight: {
        get: () => {
          measured++;
          return 20 * box.value.split("\n").length;
        },
      },
      clientHeight: {
        get: () => Math.min(Number.parseFloat(box.style.height) || 0, 200),
      },
    });
    const lines = (n: number) => Array(n).fill("A line").join("\n");

    type(lines(5));
    expect(box.style.height).toBe("100px");
    type(lines(12));
    expect(box.style.height).toBe("240px");
    measured = 0;
    type(lines(100));
    type(`${lines(100)} and more`);
    expect(measured).toBe(0);

    // A shorter text, as when it is sent.
    type(lines(2));
    expect(box.style.height).toBe("40px");
  });
});

describe("a refused send, on the fake", () => {
  it("goes back only to its own composer, and only while empty", {
    timeout: 30_000,
  }, async () => {
    const { views, flushSync, box, type } = await mountComposer();

    // Past the cap, so the client refuses it, and the box the send emptied
    // takes it back.
    const text = "x".repeat(100_001);
    type(text);
    const enter = new KeyboardEvent("keydown", { key: "Enter", bubbles: true });
    box.dispatchEvent(enter);
    flushSync();
    expect(box.value).toBe("");
    await until(() => expect(box.value).toBe(text));

    // Another chat's waits for that chat's composer.
    type("");
    const elsewhere = {
      chat: "other",
      text: "Elsewhere",
      attachments: [],
      unsent: true,
    };
    views.composer = elsewhere;
    flushSync();
    expect(box.value).toBe("");
    expect(views.composer).toBe(elsewhere);

    // Never over what the user has typed since.
    type("Typed since");
    views.composer = { chat: null, text, attachments: [], unsent: true };
    flushSync();
    expect(box.value).toBe("Typed since");
    expect(views.composer).toBeNull();
  });
});

describe("Stop, on the fake", () => {
  it("is muted while the turn waits for you", {
    timeout: 30_000,
  }, async () => {
    vi.resetModules();
    const { views, dispatch } = await startFake("signed_in");
    const { flushSync, mount, unmount } = await import("svelte");
    const Composer = (await import("./Composer.svelte")).default;
    await until(() => expect(views.homes.length).toBeGreaterThan(0));
    const target = document.body.appendChild(document.createElement("div"));
    const shown = mount(Composer, {
      target,
      props: {
        get chat() {
          return views.chat;
        },
      },
    });
    unmountComposer = () => unmount(shown);
    const stop = () => {
      flushSync();
      return target.querySelector(".stop");
    };

    // The fake's turn replies and runs a command, then asks to write a file.
    dispatch({ kind: "send", chat: null, text: "My notes", model: null });
    await until(() => {
      expect(stop()).not.toBeNull();
      expect(stop()?.classList).not.toContain("secondary");
    });
    await until(() => expect(stop()?.classList).toContain("secondary"));
  });
});
