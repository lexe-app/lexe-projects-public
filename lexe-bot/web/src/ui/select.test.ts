// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { describe, expect, it, vi } from "vitest";
import { render } from "../test/mount.svelte";
import Select from "./Select.svelte";
import type { Option } from "./select";

const ZONES: Option<string | null>[] = [
  { value: "pt", name: "Pacific", group: "By time zone" },
  { value: "et", name: "Eastern", group: "By time zone" },
  { value: "ca", name: "California", group: "By state" },
];
const CHATS: Option<string | null>[] = [
  { value: null, name: "A new chat each time" },
  { value: "notes", name: "Notes" },
  { value: "gone", name: "A deleted chat", disabled: true },
];

/** The select of `options`, `value` the chosen one, under a label. */
function select(
  options: Option<string | null>[],
  value: string | null,
  more: { placeholder?: string; disabled?: boolean } = {},
) {
  const onpick = vi.fn();
  const props = { label: "Posting to", id: "to", value, options, onpick };
  const page = render(Select, { ...props, ...more });
  const label = document.createElement("label");
  label.htmlFor = "to";
  page.target.prepend(label);
  const button = page.target.querySelector<HTMLButtonElement>("#to")!;
  const rows = () => [
    ...page.target.querySelectorAll<HTMLButtonElement>("[role=menuitemradio]"),
  ];
  const press = (element: HTMLElement) => {
    element.click();
    flushSync();
  };
  const words = (e: Element) => e.textContent?.trim();
  return {
    ...page,
    onpick,
    label,
    button,
    rows,
    press,
    open: () => press(button),
    names: () => rows().map(words),
    checked: () =>
      rows()
        .filter((row) => row.getAttribute("aria-checked") === "true")
        .map(words),
    pick: (name: string) => press(rows().find((row) => words(row) === name)!),
  };
}

describe("Select", () => {
  it("names the option of its value, and checks its row alone", () => {
    const { button, open, names, checked, set } = select(CHATS, "notes");
    expect(button.textContent?.trim()).toBe("Notes");
    expect(button.getAttribute("aria-label")).toBe("Posting to: Notes");
    open();
    expect(names()).toEqual([
      "A new chat each time",
      "Notes",
      "A deleted chat",
    ]);
    expect(checked()).toEqual(["Notes"]);
    set({ value: null });
    expect(button.textContent?.trim()).toBe("A new chat each time");
    expect(checked()).toEqual(["A new chat each time"]);
  });

  it("gives the value picked, and shows its own until that changes", () => {
    const { button, open, pick, rows, onpick } = select(CHATS, "notes");
    open();
    pick("A new chat each time");
    expect(onpick.mock.calls).toEqual([[null]]);
    expect(rows()).toEqual([]);
    expect(button.textContent?.trim()).toBe("Notes");
  });

  it("says nothing when the chosen one is picked again", () => {
    const { open, pick, rows, onpick } = select(CHATS, "notes");
    open();
    pick("Notes");
    expect(onpick).not.toHaveBeenCalled();
    expect(rows()).toEqual([]);
  });

  it("shows a value that can't be picked", () => {
    const { button, open, rows, checked, pick, onpick } = select(CHATS, "gone");
    expect(button.textContent?.trim()).toBe("A deleted chat");
    open();
    expect(checked()).toEqual(["A deleted chat"]);
    expect(rows().map((row) => row.disabled)).toEqual([false, false, true]);
    pick("A deleted chat");
    expect(onpick).not.toHaveBeenCalled();
  });

  it("lists neighbours of one group under its title", () => {
    const { target, open, names } = select(ZONES, "ca");
    open();
    const groups = [...target.querySelectorAll("fieldset")].map((group) => [
      group.querySelector("legend")?.textContent,
      group.querySelectorAll("[role=menuitemradio]").length,
    ]);
    expect(groups).toEqual([
      ["By time zone", 2],
      ["By state", 1],
    ]);
    expect(names()).toEqual(["Pacific", "Eastern", "California"]);
  });

  it("says its placeholder while no option has the value", () => {
    const more = { placeholder: "Choose one" };
    const { button, open, checked } = select(ZONES, "", more);
    expect(button.textContent?.trim()).toBe("Choose one");
    open();
    expect(checked()).toEqual([]);
  });

  it("opens from its label, unless disabled", () => {
    const { label, rows, press, set } = select(CHATS, null);
    press(label);
    expect(rows().length).toBe(3);
    press(rows()[0]);
    set({ disabled: true });
    press(label);
    expect(rows()).toEqual([]);
  });
});
