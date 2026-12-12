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

describe("cards, on the fake", () => {
  it("shows products with their pictures, and an order", {
    timeout: 60_000,
  }, async () => {
    vi.resetModules();
    const { views, dispatch } = await startFake("signed_in");
    // The cards, after the fake, so that all use the same Svelte and views.
    const { flushSync, mount, unmount } = await import("svelte");
    const ProductsCard = (await import("./ProductsCard.svelte")).default;
    const OrderCard = (await import("./OrderCard.svelte")).default;
    await until(() => expect(views.session?.kind).toBe("ready"));

    const block = async <K extends BlockContent["kind"]>(kind: K) => {
      let found: Extract<BlockContent, { kind: K }> | undefined;
      await until(() => {
        for (const { content } of views.blocks.items) {
          if (content.kind === kind)
            found = content as Extract<BlockContent, { kind: K }>;
        }
        expect(found).toBeDefined();
      });
      return found!;
    };
    let text = "Show me some products";
    dispatch({ kind: "send", chat: null, text, model: null });
    const products = await block("products");
    URL.createObjectURL = () => "blob:test";
    URL.revokeObjectURL = () => {};
    const target = document.body.appendChild(document.createElement("div"));
    const card = mount(ProductsCard, { target, props: { content: products } });
    const cards = () =>
      [...target.querySelectorAll(".product")].map((product) => [
        product.getAttribute("aria-label"),
        product.querySelector("img") ? "drawn" : "quiet",
      ]);
    // The third has no picture; the others download from the fake's blobs.
    await until(() => {
      flushSync();
      expect(cards()).toEqual([
        ["Blue enamel mug, 350 ml, $18.00, Mug Shop", "drawn"],
        ["Green stoneware mug, 400 ml, $24.50, Clay & Co", "drawn"],
        ["Red ceramic mug, 300 ml, $12.00, Mug Shop", "quiet"],
        [
          "Speckled stoneware camping mug with a lid and a wide handle, " +
            "500 ml, €29.90, Outdoor Goods Europe",
          "drawn",
        ],
      ]);
    });
    unmount(card);

    text = "Is my order delayed?";
    dispatch({ kind: "send", chat: null, text, model: null });
    const order = await block("order");
    const shown = mount(OrderCard, { target, props: { content: order } });
    unmountCard = () => unmount(shown);
    flushSync();
    expect(target.querySelector(".stopped")?.textContent).toBe("Delayed");
    expect(target.querySelector(".tracking")?.textContent).toBe(
      "1Z999AA10123456784",
    );
  });
});
