// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import { render } from "../test/mount.svelte";
import EffortPicker from "./EffortPicker.svelte";

const EFFORTS = ["none", "low", "high", "xhigh"];

/** The picker of `EFFORTS` with `value` picked, opened, and its rows. */
async function opened(value: string | null) {
  const onpick = vi.fn();
  const page = render(EffortPicker, { efforts: EFFORTS, value, onpick });
  const trigger = page.target.querySelector("button")!;
  trigger.click();
  flushSync();
  // The menu focuses a row once it shows.
  await vi.waitFor(() =>
    expect(document.activeElement?.role).toBe("menuitemradio"),
  );
  const rows = [
    ...document.querySelectorAll<HTMLElement>("[role=menuitemradio]"),
  ];
  const names = rows.map((row) => row.textContent?.trim());
  const checked = names.filter(
    (_, i) => rows[i].getAttribute("aria-checked") === "true",
  );
  return { page, trigger, rows, names, checked, onpick };
}

describe("EffortPicker", () => {
  it("lists Default, then the model's levels in order, capitalised", async () => {
    const { page, names } = await opened(null);
    expect(names).toEqual(["Default", "None", "Low", "High", "Xhigh"]);
    // Captioned as the model's menu is.
    expect(page.lines()).toEqual(["Reasoning effort"]);
  });

  it("names the picked level, and opens on it", async () => {
    const { trigger, checked } = await opened("high");
    expect(trigger.textContent?.trim()).toBe("High");
    expect(trigger.getAttribute("aria-label")).toBe("Reasoning effort: High");
    expect(checked).toEqual(["High"]);
    expect(document.activeElement?.textContent?.trim()).toBe("High");
  });

  it("is Default with none picked, or one the model lacks", async () => {
    for (const value of [null, "max"]) {
      const { page, trigger, checked } = await opened(value);
      expect(trigger.getAttribute("aria-label")).toBe(
        "Reasoning effort: Default",
      );
      expect(checked).toEqual(["Default"]);
      page.leave();
    }
  });

  it("is absent for a model with no levels", () => {
    const { target } = render(EffortPicker, {
      efforts: [],
      value: "high",
      onpick: () => {},
    });
    expect(target.children).toHaveLength(0);
  });

  it("picks a level and closes", async () => {
    const { rows, onpick } = await opened(null);
    rows[2].click();
    flushSync();
    expect(onpick.mock.calls).toEqual([["low"]]);
    expect(document.querySelector("[role=menu]")).toBeNull();
  });

  it("picks Default as null", async () => {
    const { rows, onpick } = await opened("high");
    rows[0].click();
    expect(onpick.mock.calls).toEqual([[null]]);
  });
});
