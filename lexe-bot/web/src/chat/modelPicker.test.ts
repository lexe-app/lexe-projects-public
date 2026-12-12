// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import type { ModelView } from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import ModelPicker from "./ModelPicker.svelte";

const model = (
  name: string,
  relative_cost: number | null,
  price: string | null = null,
): ModelView => ({
  id: name.toLowerCase().replaceAll(" ", "-"),
  name,
  default: false,
  relative_cost,
  price,
  sees_images: false,
});
const FLASH = model("DeepSeek V4.1 Flash", 1);
const GLM = model("GLM 5.3", 3.45);
const QWEN = model("Qwen 3.5 Coder", null);
const CAPTION = "Cost against the cheapest model";
const PRICE_CAPTION = "Prices in credits per million tokens";

/** The picker of `models` with GLM picked, opened. */
async function opened(models: ModelView[]) {
  const onpick = vi.fn();
  const page = render(ModelPicker, {
    models,
    value: GLM.id,
    label: "Model",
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
    heard: row.getAttribute("aria-label"),
    checked: row.getAttribute("aria-checked") === "true",
    focused: row === document.activeElement,
  }));
  return { page, rows, onpick };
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

  it("shows each model's cost after its name, under one caption", async () => {
    const { page, rows } = await opened([FLASH, GLM]);
    expect(rows).toEqual([
      {
        shown: "DeepSeek V4.1 Flash 1x",
        heard: "DeepSeek V4.1 Flash, the cheapest model's cost",
        checked: false,
        focused: false,
      },
      {
        shown: "GLM 5.3 3.5x",
        heard: "GLM 5.3, 3.5 times the cheapest model's cost",
        checked: true,
        focused: true,
      },
    ]);
    expect(page.lines()).toEqual([CAPTION]);
  });

  it("shows no cost for a model without one", async () => {
    const { page, rows } = await opened([FLASH, GLM, QWEN]);
    expect(rows.map((row) => row.shown)).toEqual([
      "DeepSeek V4.1 Flash 1x",
      "GLM 5.3 3.5x",
      "Qwen 3.5 Coder",
    ]);
    expect(rows[2].heard).toBeNull();
    expect(page.lines()).toEqual([CAPTION]);
  });

  it("shows each model's price under its name", async () => {
    const flash = { ...FLASH, price: "900 in · 15 cached · 2,175 out" };
    const glm = { ...GLM, price: "2,700 in · 675 cached · 8,625 out" };
    const { page, rows } = await opened([flash, glm, QWEN]);
    expect(rows.map(({ shown, heard }) => ({ shown, heard }))).toEqual([
      {
        shown: "DeepSeek V4.1 Flash 900 in · 15 cached · 2,175 out 1x",
        heard:
          "DeepSeek V4.1 Flash, the cheapest model's cost, " +
          "900 in · 15 cached · 2,175 out, in credits per million tokens",
      },
      {
        shown: "GLM 5.3 2,700 in · 675 cached · 8,625 out 3.5x",
        heard:
          "GLM 5.3, 3.5 times the cheapest model's cost, " +
          "2,700 in · 675 cached · 8,625 out, in credits per million tokens",
      },
      { shown: "Qwen 3.5 Coder", heard: null },
    ]);
    expect(page.lines()).toEqual([CAPTION, PRICE_CAPTION]);
  });

  it("has no caption when no model has a cost", async () => {
    const free = [GLM, QWEN].map((m) => ({ ...m, relative_cost: null }));
    const { page, rows } = await opened(free);
    expect(rows.map((row) => row.shown)).toEqual(["GLM 5.3", "Qwen 3.5 Coder"]);
    expect(page.lines()).toEqual([]);
  });

  it("picks a model and closes", async () => {
    const { onpick } = await opened([FLASH, GLM]);
    document.querySelector<HTMLElement>("[role=menuitemradio]")?.click();
    flushSync();
    expect(onpick).toHaveBeenCalledWith(FLASH.id);
    expect(document.querySelector("[role=menu]")).toBeNull();
  });
});
