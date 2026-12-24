// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import type {
  HomeView,
  ModelPriceView,
  ModelView,
  PrivacyLevelView,
} from "../../wasm/lexe_bot_wasm.js";
import { creditsView, freeView } from "../test/credits";
import { render } from "../test/mount.svelte";
import ModelPicker from "./ModelPicker.svelte";

/** A price of 1 credit per 1,000 words, for each kind of text. */
const PRICE: ModelPriceView = {
  reads: { per_words: "1.0", per_tokens: "715" },
  recent: { per_words: "1.0", per_tokens: "715" },
  writes: { per_words: "1.0", per_tokens: "715" },
};
const model = (
  name: string,
  relative_cost: number | null,
  price: ModelPriceView | null = PRICE,
): ModelView => ({
  id: name.toLowerCase().replaceAll(" ", "-"),
  name,
  default: false,
  relative_cost,
  price,
  sees_images: false,
  with_plan: null,
  efforts: [],
  level: "tee",
});
const FLASH = model("DeepSeek V4.1 Flash 1214", 1);
const GLM = model("GLM 5.3", 3.43);
const QWEN = model("Qwen 3.5 Coder", null, null);
const CAPTION =
  "Where are Claude and GPT? We offer only models that run in secure " +
  "hardware, where nobody else can read your chats.";
const PRICES = "How model prices work";
/** A closed lock's words, and an open one's, to a screen reader. */
const TEE = "(who can read it: only you)";
const OPEN = "(who can read it: you, and whoever runs the model)";
/** A home that checks its way to the models; the fields the lock reads. */
const CHECKED = { level: "tee" } as HomeView;

/**
 * The picker of `models` with GLM picked, opened, on `home`, for a chat at
 * `chatLevel` if given.
 */
async function opened(
  models: ModelView[],
  home: HomeView | null = CHECKED,
  chatLevel: PrivacyLevelView | null = null,
) {
  const onpick = vi.fn();
  const page = render(ModelPicker, {
    models,
    value: GLM.id,
    label: "Model",
    home,
    chatLevel,
    onpick,
  });
  page.click("GLM 5.3");
  // The menu focuses a row once it shows.
  await vi.waitFor(() =>
    expect(document.activeElement?.role).toBe("menuitemradio"),
  );
  const all = document.querySelectorAll<HTMLElement>("[role=menuitemradio]");
  const rows = [...all].map((row) => ({
    shown: row.textContent?.replace(/\s+/g, " ").trim(),
    checked: row.getAttribute("aria-checked") === "true",
    focused: row === document.activeElement,
  }));
  return { page, rows, onpick };
}

/** The open menu's parts, in order, each a row's role or a rule. */
function parts() {
  const menu = document.querySelector("[role=menu]");
  return [...(menu?.children ?? [])].map(
    (e) => e.getAttribute("role") ?? e.tagName.toLowerCase(),
  );
}

describe("ModelPicker", () => {
  it("names the picked model alone", () => {
    const page = render(ModelPicker, {
      models: [FLASH, GLM],
      value: GLM.id,
      label: "Model",
      onpick: () => {},
    });
    const trigger = page.control("GLM 5.3");
    expect(trigger.getAttribute("aria-label")).toBe("Model: GLM 5.3");
  });

  it("says why Claude and GPT are missing, over the models", async () => {
    const { page } = await opened([FLASH, GLM]);
    expect(page.lines()).toEqual([CAPTION]);
    expect(parts()).toEqual([
      "p",
      "hr",
      "menuitemradio",
      "menuitemradio",
      "hr",
      "menuitem",
    ]);
  });

  it("ends each row with its price against the cheapest, in words", async () => {
    const { rows } = await opened([FLASH, GLM]);
    expect(rows).toEqual([
      {
        shown: `DeepSeek V4.1 Flash 1214 ${TEE} Cheapest`,
        checked: false,
        focused: false,
      },
      { shown: `GLM 5.3 ${TEE} 3.4x the price`, checked: true, focused: true },
    ]);
    // A screen reader hears each row's words as they show.
    const labelled = document.querySelectorAll("[role^=menuitem][aria-label]");
    expect(labelled).toHaveLength(0);
  });

  it("leaves out a model without a price", async () => {
    const alone = { ...GLM, relative_cost: null };
    const { rows } = await opened([alone, QWEN]);
    // A price that no other compares with ends its row with nothing.
    expect(rows.map((row) => row.shown)).toEqual([`GLM 5.3 ${TEE}`]);
  });

  it("keeps the picked model, without a price too", async () => {
    const unpriced = { ...GLM, relative_cost: null, price: null };
    const { rows } = await opened([FLASH, unpriced, QWEN]);
    expect(rows.map((row) => row.shown)).toEqual([
      `DeepSeek V4.1 Flash 1214 ${TEE} Cheapest`,
      `GLM 5.3 ${TEE}`,
    ]);
  });

  it("lists every model while none has a price, and no prices", async () => {
    const unpriced = { ...GLM, relative_cost: null, price: null };
    const { rows } = await opened([unpriced, QWEN]);
    expect(rows.map((row) => row.shown)).toEqual([
      `GLM 5.3 ${TEE}`,
      `Qwen 3.5 Coder ${TEE}`,
    ]);
    expect(parts()).toEqual(["p", "hr", "menuitemradio", "menuitemradio"]);
  });

  it("reaches how prices work by the keyboard, after the models", async () => {
    await opened([FLASH, GLM]);
    const press = (key: string) =>
      document.activeElement?.dispatchEvent(
        new KeyboardEvent("keydown", { key, bubbles: true }),
      );
    press("ArrowDown");
    expect(document.activeElement?.textContent?.trim()).toBe(PRICES);
    press("ArrowDown");
    expect(document.activeElement?.textContent).toContain("DeepSeek");
  });

  it("offers Last used first, after the caption, checked while chosen, with no locks without a home", async () => {
    const lastUsed = { chosen: true, onpick: vi.fn() };
    const page = render(ModelPicker, {
      models: [FLASH, GLM],
      value: GLM.id,
      label: "Model for new chats",
      lastUsed,
      onpick: () => {},
    });
    const trigger = page.control("Last used");
    expect(trigger.getAttribute("aria-label")).toBe(
      "Model for new chats: Last used",
    );
    page.click("Last used");
    await vi.waitFor(() =>
      expect(document.activeElement?.role).toBe("menuitemradio"),
    );
    expect(parts()).toEqual([
      "p",
      "hr",
      "menuitemradio",
      "menuitemradio",
      "menuitemradio",
      "hr",
      "menuitem",
    ]);
    const all = document.querySelectorAll<HTMLElement>("[role=menuitemradio]");
    const rows = [...all].map((row) => ({
      shown: row.textContent?.replace(/\s+/g, " ").trim(),
      checked: row.getAttribute("aria-checked") === "true",
    }));
    // Settings' picker, with no home: a new chat's home isn't known there.
    expect(rows).toEqual([
      { shown: "Last used", checked: true },
      { shown: "DeepSeek V4.1 Flash 1214 Cheapest", checked: false },
      { shown: "GLM 5.3 3.4x the price", checked: false },
    ]);
    all[0].click();
    expect(lastUsed.onpick).toHaveBeenCalled();
  });

  it("shows a plan's model on the free tier, which no pick reaches", async () => {
    const onpick = vi.fn();
    const page = render(ModelPicker, {
      models: [FLASH, { ...GLM, with_plan: "With a plan" }],
      value: FLASH.id,
      label: "Model",
      onpick,
    });
    page.click("DeepSeek V4.1 Flash 1214");
    await vi.waitFor(() =>
      expect(document.activeElement?.role).toBe("menuitemradio"),
    );
    const all = [
      ...document.querySelectorAll<HTMLButtonElement>("[role=menuitemradio]"),
    ];
    expect(
      all.map((row) => row.textContent?.replace(/\s+/g, " ").trim()),
    ).toEqual(["DeepSeek V4.1 Flash 1214 Cheapest", "GLM 5.3 With a plan"]);
    expect(all.map((row) => row.disabled)).toEqual([false, true]);

    // The keys pass over it.
    document.activeElement?.dispatchEvent(
      new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }),
    );
    expect(document.activeElement?.textContent?.trim()).toBe(PRICES);
    expect(page.text()).toContain("for this chat only");
    all[1].click();
    expect(onpick).not.toHaveBeenCalled();
    all[0].click();
    expect(onpick).toHaveBeenCalledWith(FLASH.id);
  });

  it("focuses Free even when unpriced and the draft still names a plan model", async () => {
    const { rows, onpick } = await opened([
      { ...GLM, with_plan: "With a plan" },
      QWEN,
    ]);
    expect(rows.map((r) => r.focused)).toEqual([false, true]);
    (document.activeElement as HTMLButtonElement).click();
    expect(onpick).toHaveBeenCalledWith(QWEN.id);
  });

  it("keeps the unpriced draft row when Free has a price after a lapse", async () => {
    const plan = "With a plan";
    const { rows, onpick } = await opened([
      { ...GLM, price: null, relative_cost: null, with_plan: plan },
      { ...QWEN, with_plan: plan },
      FLASH,
    ]);
    expect(rows.map((r) => r.shown)).toEqual([
      `${GLM.name} ${TEE} With a plan`,
      `${FLASH.name} ${TEE} Cheapest`,
    ]);
    expect(rows.map((r) => r.focused)).toEqual([false, true]);
    const draft = document.querySelector<HTMLButtonElement>(
      "[role=menuitemradio]",
    );
    expect(draft?.disabled).toBe(true);
    (document.activeElement as HTMLButtonElement).click();
    expect(onpick).toHaveBeenCalledWith(FLASH.id);
  });

  it("offers no Free pick without a single eligible model", () => {
    const onpick = vi.fn();
    const page = render(ModelPicker, {
      models: [FLASH, GLM],
      credits: creditsView(null, { free: freeView("Free") }),
      value: FLASH.id,
      label: "Model",
      onpick,
    });
    page.click(FLASH.name);
    const rows = () => [
      ...page.target.querySelectorAll<HTMLButtonElement>(
        "[role=menuitemradio]",
      ),
    ];
    expect(rows().map((r) => r.disabled)).toEqual([true, true]);
    page.set({ models: [{ ...FLASH, level: "zdr" }] });
    expect(rows().map((r) => r.disabled)).toEqual([true]);
    rows()[0].click();
    expect(onpick).not.toHaveBeenCalled();
  });

  it.each([true, false])(
    "leaves Free settings alone (single model: %s)",
    async (single) => {
      const lastUsed = { chosen: false, onpick: vi.fn() };
      const onpick = vi.fn();
      const page = render(ModelPicker, {
        models: single
          ? [FLASH]
          : [FLASH, { ...GLM, with_plan: "With a plan" }],
        credits: single ? creditsView(null, { free: freeView("Free") }) : null,
        value: FLASH.id,
        label: "Model for new chats",
        lastUsed,
        onpick,
      });
      // Last used, then the model the free tier runs.
      for (const row of [0, 1]) {
        page.click("DeepSeek V4.1 Flash 1214");
        await vi.waitFor(() =>
          expect(document.activeElement?.role).toBe("menuitemradio"),
        );
        document
          .querySelectorAll<HTMLElement>("[role=menuitemradio]")
          [row].click();
        flushSync();
      }
      expect(lastUsed.onpick).not.toHaveBeenCalled();
      expect(onpick).not.toHaveBeenCalled();
    },
  );

  it("locks each model as the home a pick runs on sends it", async () => {
    const direct = { level: "unchecked" } as HomeView;
    const { page, rows } = await opened([FLASH, GLM], direct);
    expect(rows.map((row) => row.shown)).toEqual([
      `DeepSeek V4.1 Flash 1214 ${OPEN} Cheapest`,
      `GLM 5.3 ${OPEN} 3.4x the price`,
    ]);
    // An open lock leaves out the caption that no one else reads the chats.
    expect(page.lines()).toEqual([]);
    expect(parts()).toEqual([
      "menuitemradio",
      "menuitemradio",
      "hr",
      "menuitem",
    ]);
  });

  it("locks no model more privately than the chat's level", async () => {
    const zdr = { ...GLM, level: "zdr" } as const;
    const { page, rows } = await opened([FLASH, zdr], CHECKED, "unchecked");
    expect(rows.map((row) => row.shown)).toEqual([
      `DeepSeek V4.1 Flash 1214 ${OPEN} Cheapest`,
      `GLM 5.3 ${OPEN} 3.4x the price`,
    ]);
    expect(page.lines()).toEqual([]);
  });

  it("locks each model at its own level in a TEE chat", async () => {
    const zdr = { ...GLM, level: "zdr" } as const;
    const { rows } = await opened([FLASH, zdr], CHECKED, "tee");
    expect(rows.map((row) => row.shown)).toEqual([
      `DeepSeek V4.1 Flash 1214 ${TEE} Cheapest`,
      `GLM 5.3 ${OPEN} 3.4x the price`,
    ]);
  });

  it("shows no lock while the home's way to the models is unknown", async () => {
    const { page, rows } = await opened([FLASH, GLM], null);
    expect(rows.map((row) => row.shown)).toEqual([
      "DeepSeek V4.1 Flash 1214 Cheapest",
      "GLM 5.3 3.4x the price",
    ]);
    expect(page.lines()).toEqual([CAPTION]);
  });

  it("leaves out the caption in a chat whose own lock is open", async () => {
    const { page, rows } = await opened([FLASH, GLM], null, "unchecked");
    expect(rows.map((row) => row.shown)).toEqual([
      "DeepSeek V4.1 Flash 1214 Cheapest",
      "GLM 5.3 3.4x the price",
    ]);
    expect(page.lines()).toEqual([]);
  });

  it("picks a model and closes", async () => {
    const { onpick } = await opened([FLASH, GLM]);
    document.querySelector<HTMLElement>("[role=menuitemradio]")?.click();
    flushSync();
    expect(onpick).toHaveBeenCalledWith(FLASH.id);
    expect(document.querySelector("[role=menu]")).toBeNull();
  });

  describe("how prices work", () => {
    /** Opens the dialog of prices from the picker; its button, and it. */
    async function explain() {
      const { page, onpick } = await opened([FLASH, GLM, QWEN]);
      const trigger = page.control("GLM 5.3");
      page.click(PRICES);
      const dialog = document.querySelector("dialog")!;
      return { page, trigger, dialog, onpick };
    }

    it("opens the models' prices in a dialog over the picker", async () => {
      const { dialog, onpick } = await explain();
      expect(dialog.open).toBe(true);
      expect(document.querySelector("[role=menu]")).toBeNull();
      expect(onpick).not.toHaveBeenCalled();

      const title = dialog.getAttribute("aria-labelledby")!;
      expect(document.getElementById(title)?.textContent).toBe("Model prices");
      const names = [...dialog.querySelectorAll("tbody th")].map(
        (th) => th.textContent,
      );
      // Not the model without a price.
      expect(names).toEqual(["DeepSeek V4.1 Flash 1214", "GLM 5.3"]);
    });

    it("closes by Close, back to the picker's button", async () => {
      const { trigger, dialog } = await explain();
      dialog.querySelector<HTMLElement>("[aria-label=Close]")?.click();
      flushSync();
      expect(document.querySelector("dialog")).toBeNull();
      expect(document.activeElement).toBe(trigger);
    });

    it("closes by a click outside", async () => {
      const { trigger, dialog } = await explain();
      // A click on the backdrop targets the dialog itself.
      dialog.click();
      flushSync();
      expect(document.querySelector("dialog")).toBeNull();
      expect(document.activeElement).toBe(trigger);
    });

    it("closes by Back", async () => {
      const { trigger } = await explain();
      window.dispatchEvent(new PopStateEvent("popstate"));
      flushSync();
      expect(document.querySelector("dialog")).toBeNull();
      expect(document.activeElement).toBe(trigger);
    });
  });
});
