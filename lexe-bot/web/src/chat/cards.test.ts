// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { beforeEach, describe, expect, it } from "vitest";
import type {
  AttachmentView,
  BlockContent,
  Client,
  OrderStage,
  OrderView,
  PlaceCardView,
  ProductView,
} from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import OrderCard from "./OrderCard.svelte";
import PlacesCard from "./PlacesCard.svelte";
import ProductsCard from "./ProductsCard.svelte";

/** Each picture asked of the core, which the test answers. */
const asked: {
  hash: string;
  answer: (bytes: Uint8Array | Error) => void;
}[] = [];
connect({
  subscribe() {},
  dispatch() {},
  picture: (file: AttachmentView) =>
    new Promise<Uint8Array>((resolve, reject) =>
      asked.push({
        hash: file.hash,
        answer: (bytes) =>
          bytes instanceof Error ? reject(bytes) : resolve(bytes),
      }),
    ),
} as unknown as Client);

// Emptied before each test, not after, as the last test's cards are
// unmounted after it.
beforeEach(() => {
  asked.length = 0;
  let made = 0;
  URL.createObjectURL = () => {
    made += 1;
    return `blob:test/${made}`;
  };
  URL.revokeObjectURL = () => {};
});

/** Lets the downloads answered settle, and the card draw them. */
async function settle() {
  for (let i = 0; i < 5; i++) await Promise.resolve();
  flushSync();
}

/** Each test's pictures have hashes of their own, as the cache outlives it. */
let next = 0;
const product = (
  name: string,
  pictured = true,
  more: Partial<ProductView> = {},
): ProductView => {
  next += 1;
  const picture = pictured
    ? { hash: `hash-${next}`, name: null, media_type: "image/png", size: 9 }
    : null;
  return {
    name,
    link: `https://shop.example/${next}`,
    price: null,
    shop: null,
    note: null,
    picture,
    ...more,
  };
};
const products = (
  ...products: ProductView[]
): Extract<BlockContent, { kind: "products" }> => ({
  kind: "products",
  call: "c1",
  products,
});

/** Each card: its link, its name, its picture's state, and its words. */
function cards(target: HTMLElement) {
  return [...target.querySelectorAll(".product")].map((card) => {
    const img = card.querySelector(".box img");
    return {
      link: card.getAttribute("href"),
      name: card.getAttribute("aria-label"),
      picture: img ? img.getAttribute("src") : "quiet",
      words: [...card.querySelectorAll(".text > span")].map((e) => [
        e.className.replace(/ ?svelte-\w+/, ""),
        e.textContent,
      ]),
    };
  });
}

describe("a row of products", () => {
  it("shows each card, with its picture once drawn", async () => {
    const content = products(
      product("Blue mug", true, {
        price: "$18.00",
        shop: "Mug Shop",
        note: "Won't break",
      }),
      product("Red mug", false, { price: "$12.00" }),
      product("Green mug"),
    );
    const { target } = render(ProductsCard, { content });
    await settle();
    // The box is quiet while a picture downloads, and where there is none.
    expect(cards(target)).toEqual([
      {
        link: content.products[0].link,
        name: "Blue mug, $18.00, Mug Shop",
        picture: "quiet",
        words: [
          ["name", "Blue mug"],
          ["price", "$18.00"],
          ["shop", "Mug Shop"],
          ["note", "Won't break"],
        ],
      },
      {
        link: content.products[1].link,
        name: "Red mug, $12.00",
        picture: "quiet",
        words: [
          ["name", "Red mug"],
          ["price", "$12.00"],
        ],
      },
      {
        link: content.products[2].link,
        name: "Green mug",
        picture: "quiet",
        words: [["name", "Green mug"]],
      },
    ]);
    // Only the products with pictures download one.
    expect(asked.map((a) => a.hash)).toEqual([
      content.products[0].picture?.hash,
      content.products[2].picture?.hash,
    ]);

    // One draws; one that can't be drawn keeps its quiet box.
    asked[0].answer(new Uint8Array([1]));
    asked[1].answer(new Error("Not a picture"));
    await settle();
    expect(cards(target).map((c) => c.picture)).toEqual([
      "blob:test/1",
      "quiet",
      "quiet",
    ]);
    // The picture is the card's, which its name already says.
    expect(target.querySelector("img")?.getAttribute("alt")).toBe("");
  });

  it("opens each product's page as a reply's link does", () => {
    const content = products(
      product("Blue mug", false),
      product("Bad mug", false, { link: "javascript:alert(1)" }),
    );
    const { target } = render(ProductsCard, { content });
    const [blue, bad] = target.querySelectorAll(".product");
    expect(blue.tagName).toBe("A");
    expect(blue.getAttribute("target")).toBe("_blank");
    expect(blue.getAttribute("rel")).toBe("noopener noreferrer nofollow");
    // A link the markdown rule refuses isn't one.
    expect(bad.tagName).toBe("DIV");
    expect(bad.textContent).toContain("Bad mug");
    expect(target.querySelectorAll("a").length).toBe(1);
  });

  it("draws at most 6", () => {
    const many = Array.from({ length: 8 }, (_, n) => product(`${n}`, false));
    const { target } = render(ProductsCard, { content: products(...many) });
    expect(target.querySelectorAll(".product").length).toBe(6);
  });
});

const place = (
  name: string,
  more: Partial<PlaceCardView> = {},
): PlaceCardView => ({
  name,
  kind: null,
  address: null,
  rating: null,
  hours: null,
  note: null,
  link: null,
  picture: null,
  ...more,
});
const places = (
  ...places: PlaceCardView[]
): Extract<BlockContent, { kind: "places" }> => ({
  kind: "places",
  call: "c3",
  places,
});

/** Each card: its picture's state, its words, and each link's name and
 * address. */
function placeCards(target: HTMLElement) {
  return [...target.querySelectorAll(".place")].map((card) => {
    const img = card.querySelector(".box img");
    return {
      picture: img ? img.getAttribute("src") : "quiet",
      words: [...card.querySelectorAll(".text > span")].map((e) => [
        e.className.replace(/ ?svelte-\w+/, ""),
        e.textContent?.replace(/\s+/g, " ").trim(),
      ]),
      links: [...card.querySelectorAll("a")].map((a) => [
        a.textContent,
        a.getAttribute("aria-label"),
        a.getAttribute("href"),
      ]),
    };
  });
}

describe("a row of places", () => {
  it("shows each card's values, with its picture once drawn", async () => {
    next += 1;
    const picture = {
      hash: `hash-${next}`,
      name: null,
      media_type: "image/png",
      size: 9,
    };
    const content = places(
      place("Harbor Park Courts", {
        kind: "Tennis courts",
        address: "12 Quay Street, Bayview",
        rating: { score: "4.6", by: "Rate It", count: 1204 },
        hours: "Lights until 10 PM",
        note: "Six lit courts",
        link: "https://www.rate.example/places/1",
        picture,
      }),
      place("Elm Courts", {
        rating: { score: "4.0", by: "Rate It", count: null },
      }),
      place("Cedar Courts"),
    );
    const { target } = render(PlacesCard, { content });
    await settle();
    const map =
      "https://www.google.com/maps/search/?api=1&query=" +
      "Harbor%20Park%20Courts%2C%2012%20Quay%20Street%2C%20Bayview";
    expect(placeCards(target)).toEqual([
      {
        picture: "quiet",
        words: [
          ["name", "Harbor Park Courts"],
          ["kind", "Tennis courts"],
          ["rating", "★ 4.6 (1,204) · Rate It"],
          ["hours", "Lights until 10 PM"],
          ["address", "12 Quay Street, Bayview"],
          ["note", "Six lit courts"],
        ],
        links: [
          [
            "rate.example",
            "Harbor Park Courts on rate.example",
            "https://www.rate.example/places/1",
          ],
          ["Map", "Harbor Park Courts on a map", map],
        ],
      },
      {
        picture: "quiet",
        words: [
          ["name", "Elm Courts"],
          ["rating", "★ 4.0 · Rate It"],
        ],
        links: [],
      },
      { picture: "quiet", words: [["name", "Cedar Courts"]], links: [] },
    ]);
    // The star is drawn, and the words read without it.
    const star = target.querySelector(".rating [aria-hidden]");
    expect(star?.textContent).toBe("★");

    expect(asked.map((a) => a.hash)).toEqual([picture.hash]);
    asked[0].answer(new Uint8Array([1]));
    await settle();
    expect(placeCards(target)[0].picture).toBe("blob:test/1");
    expect(target.querySelector("img")?.getAttribute("alt")).toBe("");
  });

  it("opens its links as a reply's link does", () => {
    const content = places(
      place("Harbor Park Courts", {
        address: "12 Quay Street",
        link: "https://rate.example/places/1",
      }),
      place("Bad Courts", { link: "javascript:alert(1)" }),
    );
    const { target } = render(PlacesCard, { content });
    const links = target.querySelectorAll("a");
    expect(links.length).toBe(2);
    for (const link of links) {
      expect(link.getAttribute("target")).toBe("_blank");
      expect(link.getAttribute("rel")).toBe("noopener noreferrer nofollow");
    }
    // A link the markdown rule refuses isn't one, and with no address there
    // is no map.
    const bad = target.querySelectorAll(".place")[1];
    expect(bad.textContent).toContain("Bad Courts");
    expect(bad.querySelector("a")).toBeNull();
  });

  it("draws at most 6", () => {
    const many = Array.from({ length: 8 }, (_, n) => place(`${n}`));
    const { target } = render(PlacesCard, { content: places(...many) });
    expect(target.querySelectorAll(".place").length).toBe(6);
  });
});

const order = (
  stage: OrderStage,
  more: Partial<OrderView> = {},
): Extract<BlockContent, { kind: "order" }> => ({
  kind: "order",
  call: "c2",
  order: {
    shop: "Mug Shop",
    stage,
    items: [],
    number: null,
    total: null,
    placed: null,
    carrier: null,
    tracking: null,
    arrives: null,
    link: null,
    ...more,
  },
});

/** The steps row: its name, and each step's mark, word and whether it is
 * the one reached; or the words in its place. */
function steps(target: HTMLElement) {
  const row = target.querySelector(".steps");
  if (!row) return target.querySelector(".stopped")?.textContent ?? null;
  const each = [...row.querySelectorAll("li")].map((li) =>
    [
      li.textContent?.replace(/\s+/g, " ").trim(),
      li.getAttribute("aria-current"),
    ].join(" "),
  );
  return [row.getAttribute("aria-label"), ...each];
}

describe("an order's card", () => {
  it("marks the steps reached at each stage, in words", () => {
    const { target, set } = render(OrderCard, { content: order("ordered") });
    expect(steps(target)).toEqual([
      "Stage: Ordered",
      "● Ordered step",
      "○ Shipped ",
      "○ Out for delivery ",
      "○ Delivered ",
    ]);
    set({ content: order("out_for_delivery") });
    expect(steps(target)).toEqual([
      "Stage: Out for delivery",
      "● Ordered ",
      "● Shipped ",
      "● Out for delivery step",
      "○ Delivered ",
    ]);
    set({ content: order("delivered") });
    expect(steps(target)?.slice(-1)).toEqual(["● Delivered step"]);
    // Delayed or cancelled is said in place of the row.
    set({ content: order("delayed") });
    expect(steps(target)).toBe("Delayed");
    set({ content: order("cancelled") });
    expect(steps(target)).toBe("Cancelled");
  });

  it("shows what the shop said, and its link by the stage", () => {
    const content = order("shipped", {
      number: "MS-1",
      items: ["Blue mug", "Red mug", "3", "4", "5", "6", "7"],
      total: "$30.00",
      placed: "Dec 3",
      carrier: "UPS",
      tracking: "1Z999",
      arrives: "Today",
      link: "https://shop.example/orders/1",
    });
    const { target, control, set } = render(OrderCard, { content });
    const facts = () =>
      [...target.querySelectorAll(".facts > *")]
        .map((e) => e.textContent?.trim())
        .join(" ");
    expect(target.querySelector("section")?.getAttribute("aria-label")).toBe(
      "Order from Mug Shop",
    );
    expect(target.querySelector("header")?.textContent).toContain("Order MS-1");
    expect(target.querySelectorAll(".items li").length).toBe(6);
    expect(facts()).toBe(
      "Total $30.00 Placed Dec 3 Arrives Today Carrier UPS Tracking 1Z999",
    );
    expect(target.querySelector(".tracking")?.textContent).toBe("1Z999");
    const track = control("Track order");
    expect(track.getAttribute("href")).toBe("https://shop.example/orders/1");
    expect(track.getAttribute("target")).toBe("_blank");

    set({
      content: { ...content, order: { ...content.order, stage: "delivered" } },
    });
    expect(facts()).toContain("Arrived Today");
    control("View order");
    set({
      content: order("shipped", { link: "javascript:alert(1)" }),
    });
    expect(target.querySelectorAll("a").length).toBe(0);
  });
});
