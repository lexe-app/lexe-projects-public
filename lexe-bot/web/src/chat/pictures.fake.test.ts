// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

const until = (check: () => void, timeout = 20_000) =>
  vi.waitFor(check, { timeout, interval: 10 });

let unmountCard = () => {};
afterEach(() => {
  unmountCard();
  document.body.replaceChildren();
});

describe("a card of pictures, on the fake", () => {
  it("shows a picture the core's check refuses as its caption alone", {
    timeout: 60_000,
  }, async () => {
    vi.resetModules();
    const { views, dispatch } = await startFake("signed_in");
    // The card, after the fake, so that both use the same Svelte and views.
    const { flushSync, mount, unmount } = await import("svelte");
    const PicturesCard = (await import("./PicturesCard.svelte")).default;
    await until(() => expect(views.session?.kind).toBe("ready"));

    // The fake's third mug, with "broken", is a PNG whose header claims
    // 30,000 by 30,000 pixels.
    const text = "Show me a broken picture";
    dispatch({ kind: "send", chat: null, text, model: null });
    let content: Extract<BlockContent, { kind: "pictures" }> | undefined;
    await until(() => {
      for (const { content: c } of views.blocks.items) {
        if (c.kind === "pictures") content = c;
      }
      expect(content).toBeDefined();
    });
    URL.createObjectURL = () => "blob:test";
    URL.revokeObjectURL = () => {};
    const target = document.body.appendChild(document.createElement("div"));
    const card = mount(PicturesCard, { target, props: { content: content! } });
    unmountCard = () => unmount(card);

    const pictures = () =>
      [...target.querySelectorAll(".picture")].map((picture) => [
        picture.querySelector("img") ? "drawn" : "not drawn",
        picture.querySelector(".box") ? "box" : "no box",
        picture.querySelector(".caption")?.textContent,
      ]);
    await until(() => {
      flushSync();
      expect(pictures()).toEqual([
        ["drawn", "box", "Blue enamel mug, 350 ml"],
        ["drawn", "box", "Green stoneware mug, 400 ml"],
        ["not drawn", "no box", "Red ceramic mug, 300 ml"],
      ]);
    });
  });
});
