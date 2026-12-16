import { describe, expect, it } from "vitest";
import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { entries, inView, keepPin } from "./sections";

const homes = [
  { id: "cloud", kind: "cloud", name: "Cloud" },
  { id: "laptop", kind: "machine", name: "Work laptop" },
] as HomeView[];

describe("the nav's entries", () => {
  const labels = (settings: boolean, of: HomeView[]) =>
    entries(settings, of).map((entry) => [
      entry.label,
      entry.under?.map((home) => home.label),
    ]);

  it("are the sections in the page's order, each home under Homes", () => {
    expect(labels(true, homes)).toEqual([
      ["Account", undefined],
      ["Password", undefined],
      ["Recovery code", undefined],
      ["About you", undefined],
      ["Agent", undefined],
      ["Homes", ["Cloud", "Work laptop"]],
      ["Verification", undefined],
      ["This device", undefined],
      ["Delete account", undefined],
    ]);
  });

  it("are without About you, Agent and Verification until the settings come", () => {
    expect(labels(false, [])).toEqual([
      ["Account", undefined],
      ["Password", undefined],
      ["Recovery code", undefined],
      ["Homes", []],
      ["This device", undefined],
      ["Delete account", undefined],
    ]);
  });

  it("show a home's icon by its kind", () => {
    const icons = entries(false, homes).flatMap((entry) =>
      (entry.under ?? []).map((home) => home.icon),
    );
    expect(icons).toEqual(["cloud", "laptop"]);
  });

  it("go to each home by its id, which a rename keeps", () => {
    const renamed = [{ id: "laptop", name: "Desk" }] as HomeView[];
    const [before, after] = [homes, renamed].map((of) =>
      entries(true, of).flatMap((entry) => entry.under ?? []),
    );
    expect(before[1].id).toBe(after[0].id);
    expect(after[0].label).toBe("Desk");
  });
});

describe("the entry in view", () => {
  /** A view 800 px high, scrolled `scrolled` down content 5000 px high. */
  const view = (scrolled: number) => ({ scrolled, height: 800, content: 5000 });

  it("is the first at the top", () => {
    expect(inView([72, 320, 900], view(0))).toBe(0);
  });

  it("is the last to rise to a quarter of the way down", () => {
    expect(inView([-400, 200, 600], view(1000))).toBe(1);
    expect(inView([-400, 201, 600], view(1000))).toBe(0);
  });

  it("is the first while none has risen that far", () => {
    expect(inView([300, 600], view(0))).toBe(0);
  });

  it("is the last at the end, which is too short to rise that far", () => {
    expect(inView([-900, 100, 500], view(4200))).toBe(2);
    expect(inView([-900, 100, 500], view(4198))).toBe(1);
  });

  it("is by the tops on a page too short to scroll", () => {
    const short = { scrolled: 0, height: 800, content: 800 };
    expect(inView([72, 500], short)).toBe(0);
  });
});

describe("an entry the user went to", () => {
  const pin = { id: "device-title", scrolled: 4200, there: false };

  it("stays on the way there, and once there", () => {
    expect(keepPin(pin, 2000)).toBe(pin);
    const there = keepPin(pin, 4200);
    expect(there).toEqual({ ...pin, there: true });
    expect(keepPin(there!, 4200.5)).toBe(there);
  });

  it("goes once the view moves on from there", () => {
    const there = { ...pin, there: true };
    expect(keepPin(there, 4150)).toBeNull();
  });
});
