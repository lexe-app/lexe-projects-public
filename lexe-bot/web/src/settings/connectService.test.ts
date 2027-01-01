// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import type { Client, HomeView, Update } from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import ConnectService from "./ConnectService.svelte";

/** Gives the page an update, as the core does. */
let update: (update: Update) => void = () => {};
connect({
  subscribe(apply: (update: Update) => void) {
    update = apply;
  },
  dispatch() {},
} as unknown as Client);
afterEach(() => update({ kind: "homes", homes: [] }));

const home = (id: string, name: string) =>
  ({
    id,
    kind: "machine",
    name,
    state: { kind: "online" },
    connections: [],
    connectors: [],
    connect: { can: null, flow: null, listed: null },
  }) as unknown as HomeView;
const HOMES = [
  home("a", "Cloud"),
  home("b", "Work laptop"),
  home("c", "Attic"),
];

/** The page offering the homes `ids`, and its choice of home. */
function page(...ids: string[]) {
  update({ kind: "homes", homes: HOMES } as Update);
  const { target, text } = render(ConnectService, { homes: ids });
  const words = (e: Element) => e.textContent?.trim();
  const label = target.querySelector("label");
  /** The button that the label names, if it shows. */
  const button = () =>
    label && target.querySelector<HTMLElement>(`[id="${label.htmlFor}"]`);
  const rows = () => [
    ...target.querySelectorAll<HTMLElement>("[role=menuitemradio]"),
  ];
  const press = (e: HTMLElement) => {
    e.click();
    flushSync();
  };
  const checked = () =>
    rows()
      .filter((row) => row.getAttribute("aria-checked") === "true")
      .map(words);
  return { text, words, label, button, rows, press, checked };
}

describe("Connect a service", () => {
  it("offers the homes that can, the first one chosen", () => {
    const { text, words, label, button, rows, press, checked } = page("b", "c");
    expect(words(label!)).toBe("Connect to");
    expect(words(button()!)).toBe("Work laptop");
    expect(text()).toContain("Waiting for Work laptop to show");

    press(label!);
    expect(rows().map(words)).toEqual(["Work laptop", "Attic"]);
    expect(checked()).toEqual(["Work laptop"]);
    press(rows()[1]);
    expect(words(button()!)).toBe("Attic");
    expect(text()).toContain("Waiting for Attic to show");
    press(button()!);
    expect(checked()).toEqual(["Attic"]);
  });

  it("goes back to the first home when the chosen one leaves", () => {
    const { words, button, rows, press } = page("a", "b", "c");
    press(button()!);
    press(rows()[2]);
    expect(words(button()!)).toBe("Attic");
    update({ kind: "homes", homes: HOMES.slice(0, 2) } as Update);
    flushSync();
    expect(words(button()!)).toBe("Cloud");
  });

  it("only names a home that is alone", () => {
    const { text, label } = page("b");
    expect(label).toBeNull();
    expect(text()).toContain("Connect to Work laptop");
  });
});
