// @vitest-environment happy-dom
import { createRawSnippet, flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "../test/mount.svelte";
import Menu from "./Menu.svelte";

beforeEach(() => void vi.useFakeTimers({ toFake: ["Date"] }));
afterEach(() => void vi.useRealTimers());

/** A menu of `names`, the one at `checked` the picked one, if any. */
function menu(names: string[], checked?: number) {
  const rows = names.map((name, i) =>
    checked === undefined
      ? `<button type="button" role="menuitem">${name}</button>`
      : `<button type="button" role="menuitemradio"
          aria-checked="${i === checked}"><svg></svg> ${name}</button>`,
  );
  const page = render(Menu, {
    label: "Places",
    triggerId: "places",
    children: createRawSnippet(() => ({
      render: () => `<div>${rows.join("")}</div>`,
    })),
  });
  const trigger = page.target.querySelector<HTMLElement>("#places")!;
  const shown = () => page.target.querySelector("[role=menu]") !== null;
  const focused = () => document.activeElement?.textContent?.trim();
  /** Presses `key` where the focus is; returns whether the page took it. */
  const press = (key: string, more: KeyboardEventInit = {}) => {
    const init = { key, bubbles: true, cancelable: true, ...more };
    const e = new KeyboardEvent("keydown", init);
    document.activeElement!.dispatchEvent(e);
    flushSync();
    return e.defaultPrevented;
  };
  const type = (text: string) => {
    for (const letter of text) press(letter);
    return focused();
  };
  /** Opens it by `key` on the trigger, until an item has the focus. */
  const open = async (key = "ArrowDown") => {
    trigger.focus();
    expect(press(key)).toBe(true);
    await vi.waitFor(() =>
      expect(document.activeElement?.role).toMatch(/^menuitem/),
    );
    return focused();
  };
  return { ...page, trigger, shown, focused, press, type, open };
}

const PLACES = [
  "Canada",
  "Chile",
  "Cook Islands",
  "New Caledonia",
  "New Zealand",
];

describe("Menu", () => {
  it("opens by Down and Up on its trigger, on the checked item", async () => {
    for (const key of ["ArrowDown", "ArrowUp"]) {
      expect(await menu(PLACES).open(key)).toBe("Canada");
      expect(await menu(PLACES, 2).open(key)).toBe("Cook Islands");
    }
    const { trigger, shown, press } = menu(PLACES);
    trigger.focus();
    expect(press("ArrowDown", { metaKey: true })).toBe(false);
    expect(press("a")).toBe(false);
    expect(shown()).toBe(false);
  });

  it("goes to the item whose words start with what is typed", async () => {
    const { type, open } = menu(PLACES, 0);
    await open();
    expect(type("CO")).toBe("Cook Islands");
    vi.advanceTimersByTime(500);
    // No item starts with it, though "New Zealand" has a word that does.
    expect(type("z")).toBe("Cook Islands");
  });

  it("goes around the end, and stays while what is typed still fits", async () => {
    const { type, open } = menu(PLACES, 3);
    await open();
    expect(type("ch")).toBe("Chile");
    expect(type("i")).toBe("Chile");
  });

  it("goes on to the next item at the same letter again", async () => {
    const { type, open } = menu(PLACES, 0);
    await open();
    expect(type("c")).toBe("Chile");
    expect(type("c")).toBe("Cook Islands");
    expect(type("c")).toBe("Canada");
    vi.advanceTimersByTime(500);
    expect(type("c")).toBe("Chile");
  });

  it("forgets what was typed after a pause", async () => {
    const { type, open } = menu(PLACES, 0);
    await open();
    type("c");
    vi.advanceTimersByTime(499);
    expect(type("o")).toBe("Cook Islands");
    vi.advanceTimersByTime(500);
    expect(type("n")).toBe("New Caledonia");
  });

  it("takes a space as a letter only while typing", async () => {
    const { type, press, focused, open } = menu(PLACES, 0);
    await open();
    expect(press(" ")).toBe(false);
    type("new");
    expect(press(" ")).toBe(true);
    expect(type("z")).toBe("New Zealand");
    vi.advanceTimersByTime(500);
    expect(press(" ")).toBe(false);
    expect(focused()).toBe("New Zealand");
  });

  it("closes at a press on its trigger's label, as it opened", () => {
    const { target, trigger, shown } = menu(PLACES, 0);
    const label = document.createElement("label");
    label.htmlFor = "places";
    target.prepend(label);
    const press = (on: HTMLElement) => {
      on.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
      on.click();
      flushSync();
    };
    press(label);
    expect(shown()).toBe(true);
    press(label);
    expect(shown()).toBe(false);
    expect(document.activeElement).toBe(trigger);

    // A press elsewhere closes it too, and doesn't take the focus back.
    press(label);
    target.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    flushSync();
    expect(shown()).toBe(false);
  });

  it("scrolls to each item it goes to, which focus alone may leave cut", async () => {
    const { press, type, open } = menu(PLACES, 1);
    const seen: (string | undefined)[] = [];
    const scroll = vi.spyOn(Element.prototype, "scrollIntoView");
    scroll.mockImplementation(function (this: Element, how) {
      expect(how).toEqual({ block: "nearest" });
      seen.push(this.textContent?.trim());
    });
    await open();
    press("ArrowDown");
    press("End");
    type("ca");
    expect(seen).toEqual([
      "Chile",
      "Cook Islands",
      "New Zealand",
      "Canada",
      "Canada",
    ]);
    scroll.mockRestore();
  });

  it("leaves a shortcut to the browser", async () => {
    const { press, focused, open } = menu(PLACES, 0);
    await open();
    for (const held of ["ctrlKey", "metaKey", "altKey"])
      expect(press("n", { [held]: true })).toBe(false);
    expect(focused()).toBe("Canada");
  });
});
