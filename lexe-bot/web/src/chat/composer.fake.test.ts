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
  const box = target.querySelector(BOX)!;
  const type = (value: string) => {
    fillBox(box, value);
    flushSync();
  };
  return { views, flushSync, box, type };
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
