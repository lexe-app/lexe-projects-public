// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import type { ModelView, PriceView } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import ModelPrices from "./ModelPrices.svelte";

const price = (per_words: string, per_tokens: string): PriceView => ({
  per_words,
  per_tokens,
});
const model = (name: string, price: ModelView["price"]): ModelView => ({
  id: name.toLowerCase(),
  name,
  default: false,
  relative_cost: null,
  price,
  sees_images: false,
  with_plan: null,
  efforts: [],
  level: "tee",
});
const MODELS = [
  model("Flash", {
    reads: price("1.3", "900"),
    recent: price("0.02", "15"),
    writes: price("3.0", "2,175"),
  }),
  model("Coder", null),
];

/** `e`'s words, its runs of space as one. */
const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();

describe("ModelPrices", () => {
  const show = () => render(ModelPrices, { id: "prices", models: MODELS });

  it("names itself, and says prices are in credits", () => {
    const page = show();
    const table = page.target.querySelector("table")!;
    expect(table.getAttribute("aria-labelledby")).toBe("prices");
    expect(document.getElementById("prices")?.textContent).toBe("Model prices");
    expect(page.lines()[0]).toBe("Models are priced in credits.");
  });

  it("shows each model's price per 1,000 words, over per million tokens, if it has one", () => {
    const { target } = show();
    const rows = [...target.querySelectorAll("thead tr, tbody tr")].map((tr) =>
      [...tr.children].map(words),
    );
    expect(rows).toEqual([
      ["Model", "Reads", "Recent", "Writes"],
      ["Flash", "1.3 900", "0.02 15", "3.0 2,175"],
    ]);
    const tokens = [...target.querySelectorAll("tbody .tokens")].map(words);
    expect(tokens).toEqual(["900", "15", "2,175"]);
  });

  it("says the units under the prices, and what each kind of text is", () => {
    const page = show();
    const units = page.target.querySelector("tfoot td[colspan='3']")!;
    expect(words(units)).toBe(
      "credits per 1,000 words* credits per million tokens",
    );
    const terms = [...page.target.querySelectorAll("dt, dd")].map(words);
    expect(terms).toEqual([
      "Reads (input)",
      "Reads is text that the model sees for the first time, such as your " +
        "message, a file or a web page.",
      "Recent (cached input)",
      "Recent is chat history that the model sees again. A model doesn't " +
        "have a memory, so the whole chat is sent again each time the " +
        "model replies or uses a tool. After a break of a few minutes to a " +
        "few hours, the chat no longer counts as Recent, so you pay the " +
        "Reads price for the chat once, at the next reply.",
      "Writes (output)",
      "Writes is the model's reply, and the model's thinking before the " +
        "reply.",
    ]);
    expect(page.lines().at(-1)).toBe(
      "* Models charge by the token, not by the word. 1,000 words are " +
        "about 1,400 tokens.",
    );
  });
});
