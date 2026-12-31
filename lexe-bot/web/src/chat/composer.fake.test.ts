// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { BOX, boxText, fillBox } from "../test/box";
import { startFake } from "../test/fake";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });

let unmountComposer = () => {};
afterEach(() => {
  unmountComposer();
  document.body.replaceChildren();
  vi.unstubAllGlobals();
});

/**
 * The composer of the chat that is open on the fake, a new one at first; its
 * box, and typing in it.
 */
async function mountComposer() {
  vi.resetModules();
  const { views, dispatch } = await startFake("signed_in");
  // The composer, after the fake, so that both use the same Svelte and
  // views.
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
  flushSync();
  const box = target.querySelector<HTMLElement>(BOX)!;
  const type = (value: string) => {
    fillBox(box, value);
    flushSync();
  };
  return { views, dispatch, flushSync, target, box, type };
}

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
    expect(boxText(box)).toBe("");
    await until(() => expect(boxText(box)).toBe(text));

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
    expect(boxText(box)).toBe("");
    expect(views.composer).toBe(elsewhere);

    // Never over what the user has typed since.
    type("Typed since");
    views.composer = { chat: null, text, attachments: [], unsent: true };
    flushSync();
    expect(boxText(box)).toBe("Typed since");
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

describe("a pick of a model or an effort, on the fake", () => {
  type Shown = Awaited<ReturnType<typeof mountComposer>>;

  /**
   * The button of the menu named `label`, once the menu can be opened and,
   * after a pick, the button no longer has the name it had `before`.
   */
  async function ready(
    { target, flushSync }: Shown,
    label: string,
    before: string | null = null,
  ) {
    const button = () =>
      target.querySelector<HTMLButtonElement>(
        `[aria-label^="${label}: "]:not([aria-busy], :disabled)`,
      );
    await until(() => {
      flushSync();
      expect(button()).not.toBeNull();
      expect(button()?.getAttribute("aria-label")).not.toBe(before);
    });
    return button()!;
  }

  /** Opens that menu: its button, and the choice the focus starts on. */
  async function open(shown: Shown, label: string) {
    const button = await ready(shown, label);
    button.focus();
    button.click();
    await until(() =>
      expect(document.activeElement?.role).toBe("menuitemradio"),
    );
    return { button, picked: document.activeElement as HTMLElement };
  }

  /** Another choice of the open menu than `picked`. */
  const another = (picked: HTMLElement) =>
    [
      ...document.querySelectorAll<HTMLElement>(
        "[role=menuitemradio]:not(:disabled)",
      ),
    ].find((row) => row !== picked)!;

  const closed = () => expect(document.querySelector("[role=menu]")).toBeNull();

  /** Makes the open chat one that the fake has answered in. */
  async function openChat({ views, dispatch, flushSync }: Shown) {
    dispatch({ kind: "send", chat: null, text: "Hello", model: null });
    await until(() => {
      flushSync();
      expect(views.chat?.pending).toBe(false);
    });
  }

  for (const where of ["a new chat", "an open chat"]) {
    for (const label of ["Model", "Reasoning effort"]) {
      it(`focuses the box in ${where}: ${label}`, {
        timeout: 30_000,
      }, async () => {
        const shown = await mountComposer();
        if (where === "an open chat") await openChat(shown);

        const first = await open(shown, label);
        const before = first.button.getAttribute("aria-label");
        another(first.picked).click();
        await until(() => expect(document.activeElement).toBe(shown.box));
        closed();

        // It stays there once the pick has taken effect.
        await ready(shown, label, before);
        expect(document.activeElement).toBe(shown.box);

        // The choice already picked counts too.
        const again = await open(shown, label);
        again.picked.click();
        await until(() => expect(document.activeElement).toBe(shown.box));
        closed();
      });
    }
  }

  it("leaves the focus on the menu's button on a touch screen", {
    timeout: 30_000,
  }, async () => {
    vi.stubGlobal("matchMedia", (query: string) => ({
      matches: query === "(pointer: coarse)",
      addEventListener() {},
      removeEventListener() {},
    }));
    const shown = await mountComposer();
    const focused = vi.fn();
    shown.box.addEventListener("focus", focused);
    for (const label of ["Model", "Reasoning effort"]) {
      const { button, picked } = await open(shown, label);
      const before = button.getAttribute("aria-label");
      another(picked).click();
      await ready(shown, label, before);
      closed();
      expect(document.activeElement).toBe(button);
    }
    expect(focused).not.toHaveBeenCalled();
  });

  it("leaves the focus on the menu's button on Escape", {
    timeout: 30_000,
  }, async () => {
    const shown = await mountComposer();
    const focused = vi.fn();
    shown.box.addEventListener("focus", focused);
    for (const label of ["Model", "Reasoning effort"]) {
      const { button, picked } = await open(shown, label);
      picked.dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
      );
      await until(closed);
      expect(document.activeElement).toBe(button);
    }
    expect(focused).not.toHaveBeenCalled();
  });
});
