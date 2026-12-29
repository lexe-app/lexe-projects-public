// @vitest-environment happy-dom
import { type ComponentProps, flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import { render } from "../test/mount.svelte";
import EffortPicker from "./EffortPicker.svelte";

const EFFORTS = ["none", "low", "high", "xhigh"];

type Props = ComponentProps<typeof EffortPicker>;

/** The picker of `EFFORTS` with `value` picked, and the rest as `props`. */
function shown(value: string | null, props: Partial<Props> = {}) {
  const onpick = vi.fn();
  const all: Props = { efforts: EFFORTS, value, onpick, ...props };
  const page = render(EffortPicker, all);
  const trigger = page.target.querySelector("button")!;
  /** Clicks the trigger, and tells whether its menu is then open. */
  const press = () => {
    trigger.click();
    flushSync();
    return document.querySelector("[role=menu]") !== null;
  };
  return { page, trigger, press, onpick };
}

/** The same picker, opened, and its rows. */
async function opened(value: string | null, props: Partial<Props> = {}) {
  const { page, trigger, press, onpick } = shown(value, props);
  press();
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

  it("can't be opened while a pick is on its way, which it names", () => {
    const { page, trigger, press } = shown("high", { waits: "named" });
    expect(trigger.getAttribute("aria-label")).toBe("Reasoning effort: High");
    expect(trigger.textContent?.trim()).toBe("High");
    // A loading circle, in the chevron's place.
    expect(trigger.querySelector(".spinner")).not.toBeNull();
    expect(trigger.querySelector("svg")).toBeNull();
    // Busy, not disabled, so that the focus stays on it.
    expect(trigger.getAttribute("aria-busy")).toBe("true");
    expect(trigger.getAttribute("aria-disabled")).toBe("true");
    expect(trigger.disabled).toBe(false);
    trigger.focus();
    expect(press()).toBe(false);
    expect(document.activeElement).toBe(trigger);

    page.set({ waits: null });
    expect(trigger.getAttribute("aria-busy")).toBeNull();
    expect(trigger.getAttribute("aria-disabled")).toBeNull();
    expect(trigger.querySelector(".spinner")).toBeNull();
    expect(trigger.querySelector("svg")).not.toBeNull();
    expect(press()).toBe(true);
  });

  it("names none until the effort is known, keeping its room", () => {
    const { page, trigger, press } = shown("high", { waits: "unnamed" });
    expect(trigger.getAttribute("aria-label")).toBe("Reasoning effort");
    expect(trigger.getAttribute("aria-busy")).toBe("true");
    expect(trigger.querySelector(".spinner")).not.toBeNull();
    // The name is there for its width alone, unseen and unsaid.
    const name = trigger.querySelector(".picked")!;
    expect(name.textContent?.trim()).toBe("High");
    expect(name.classList.contains("unseen")).toBe(true);
    expect(name.getAttribute("aria-hidden")).toBe("true");
    expect(press()).toBe(false);

    page.set({ waits: null });
    expect(trigger.getAttribute("aria-label")).toBe("Reasoning effort: High");
    expect(name.classList.contains("unseen")).toBe(false);
    expect(name.getAttribute("aria-hidden")).toBeNull();
    expect(press()).toBe(true);
  });

  it("closes, the focus on it, once it waits", async () => {
    const { page, trigger } = await opened("high");
    page.set({ waits: "named" });
    expect(document.querySelector("[role=menu]")).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it("offers Last used first, the choice while chosen", async () => {
    const lastUsed = { chosen: true, onpick: vi.fn() };
    const { page, trigger, rows, names, checked, onpick } = await opened(
      "high",
      { label: "Effort for new chats", field: true, lastUsed },
    );
    expect(names).toEqual([
      "Last used",
      "Default",
      "None",
      "Low",
      "High",
      "Xhigh",
    ]);
    expect(trigger.textContent?.trim()).toBe("Last used");
    expect(trigger.getAttribute("aria-label")).toBe(
      "Effort for new chats: Last used",
    );
    expect(checked).toEqual(["Last used"]);
    // The menu's caption is the composer's.
    expect(page.lines()).toEqual(["Reasoning effort"]);

    rows[0].click();
    expect(lastUsed.onpick).toHaveBeenCalledOnce();
    expect(onpick).not.toHaveBeenCalled();
  });

  it("names the level under Last used, once it isn't the choice", async () => {
    const lastUsed = { chosen: false, onpick: vi.fn() };
    const { trigger, rows, checked, onpick } = await opened("high", {
      lastUsed,
    });
    expect(trigger.textContent?.trim()).toBe("High");
    expect(checked).toEqual(["High"]);
    rows[1].click();
    expect(onpick.mock.calls).toEqual([[null]]);
    expect(lastUsed.onpick).not.toHaveBeenCalled();
  });
});
