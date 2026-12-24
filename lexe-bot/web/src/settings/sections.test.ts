import { describe, expect, it } from "vitest";
import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import {
  entries,
  homeTitle,
  inView,
  keepPin,
  type Pin,
  sectionAt,
  settingsPath,
} from "./sections";

describe("the navbar's entries", () => {
  const listed = (settings: boolean) =>
    entries(settings).map(({ section, icon, label }) => [
      label,
      icon,
      settingsPath(section),
    ]);

  it("are the five sections, in the page's order", () => {
    expect(listed(true)).toEqual([
      ["Account", "user", "/settings/account"],
      ["Agent", "bot", "/settings/agent"],
      ["Homes", "house", "/settings/homes"],
      ["This device", "monitor", "/settings/device"],
      ["Verification", "shield-check", "/settings/verification"],
    ]);
  });

  it("are without Agent and Verification until the settings come", () => {
    expect(listed(false).map(([label]) => label)).toEqual([
      "Account",
      "Homes",
      "This device",
    ]);
  });
});

describe("the section at a path", () => {
  it("is the one whose page it is, and none for Settings itself", () => {
    for (const { section } of entries(true)) {
      expect(sectionAt(settingsPath(section))).toBe(section);
    }
    expect(sectionAt(settingsPath())).toBeUndefined();
    expect(sectionAt("/settings/nope")).toBeUndefined();
  });
});

describe("a home's name", () => {
  it("has the home's id, which a rename keeps", () => {
    const [before, after] = ["Work laptop", "Desk"].map((name) =>
      homeTitle({ id: "laptop", name } as HomeView),
    );
    expect(before).toBe("home-laptop-title");
    expect(after).toBe(before);
  });
});

describe("the subsection in view", () => {
  /** A view 800 px high, scrolled `scrolled` down `content` px of content. */
  const view = (scrolled: number, content = 5000) => ({
    scrolled,
    height: 800,
    content,
  });

  it("is the first at the top, over those that begin close under it", () => {
    expect(inView([24, 76, 180], view(0))).toBe(0);
    expect(inView([72, 320, 900], view(0))).toBe(0);
    expect(inView([300, 600], view(0))).toBe(0);
  });

  it("is the first to begin in the view's first quarter", () => {
    expect(inView([-400, 200, 600], view(1000))).toBe(1);
    expect(inView([-10, 60, 150], view(1000))).toBe(1);
  });

  it("is the last above the view while none begins in that quarter", () => {
    expect(inView([-400, 201, 600], view(1000))).toBe(0);
  });

  it("is one that a click left a fraction above the top", () => {
    expect(inView([-0.4, 52, 180], view(1000))).toBe(0);
  });

  it("is each of the last in turn, the last at the end", () => {
    expect(inView([-500, 500, 900], view(3800))).toBe(1);
    expect(inView([-700, 300, 700], view(4000))).toBe(2);
    expect(inView([-900, 100, 500], view(4200))).toBe(2);
  });

  it("goes from the first to the last on a page that scrolls a little", () => {
    expect(inView([72, 400, 700], view(0, 900))).toBe(0);
    expect(inView([-28, 300, 600], view(100, 900))).toBe(2);
  });

  it("is the first on a page too short to scroll", () => {
    expect(inView([72, 500], view(0, 800))).toBe(0);
  });
});

describe("a subsection the user went to", () => {
  const headings = Array.from({ length: 5 }, (_, i) => {
    return { id: `${i}` } as HTMLElement;
  });
  const went = (row: number): Pin => ({
    heading: headings[row],
    scrolled: 4200,
    nearest: Number.POSITIVE_INFINITY,
  });

  /** The pin at row 2, as the view goes to each of `stops` in turn. */
  const along = (...stops: number[]) =>
    stops.reduce<Pin | null>(
      (pin, scrolled) => pin && keepPin(pin, { scrolled, seen: 4, headings }),
      went(2),
    );

  /** Whether a pin at `row`, there with `rest` in view, holds with `seen`. */
  const holds = (row: number, rest: number, seen: number, off = 25) => {
    const there = { ...went(row), nearest: 0, rest: headings[rest] };
    const kept = [-off, off].map((by) =>
      keepPin(there, { scrolled: 4200 + by, seen, headings }),
    );
    // Up or down.
    expect(new Set(kept).size).toBe(1);
    expect([there, null]).toContain(kept[0]);
    return kept[0] === there;
  };

  it("stays on the way there, and notes how near it has been", () => {
    expect(along(2000)).toEqual({ ...went(2), nearest: 2200 });
    expect(along(2000, 4150)).toEqual({ ...went(2), nearest: 50 });
  });

  it("stays through a small scroll back on the way", () => {
    expect(along(2000, 1976)).toEqual({ ...went(2), nearest: 2200 });
    expect(along(2000, 1976, 4200)?.rest).toBe(headings[4]);
  });

  it("goes once the page is taken back on the way", () => {
    expect(along(2000, 1975)).toBeNull();
    // From the nearest it was, by however many scrolls.
    expect(along(2000, 1990, 1980, 1975)).toBeNull();
  });

  it("goes once the page is taken past there", () => {
    expect(along(4190, 4234)).not.toBeNull();
    expect(along(4190, 4235)).toBeNull();
  });

  it("is there within a pixel, and notes what is in view then", () => {
    for (const scrolled of [4199, 4200, 4201]) {
      expect(along(2000, scrolled)?.rest).toBe(headings[4]);
    }
    for (const scrolled of [4198, 4202]) {
      expect(along(2000, scrolled)).toEqual({ ...went(2), nearest: 2 });
    }
  });

  it("holds through a small scroll, whatever is in view", () => {
    for (const seen of [0, 1, 2, 3, 4]) {
      expect(holds(2, 4, seen, 24)).toBe(true);
      expect(holds(2, 2, seen, 24)).toBe(true);
    }
  });

  it("goes past a small scroll if it was itself in view there", () => {
    for (const seen of [1, 2, 3]) expect(holds(2, 2, seen)).toBe(false);
  });

  it("holds until what is in view, from below, reaches or crosses it", () => {
    expect([4, 3, 2, 1].map((seen) => holds(2, 4, seen))).toEqual([
      true,
      true,
      false,
      false,
    ]);
  });

  it("goes once what is in view is farther from it than it was", () => {
    expect(holds(1, 3, 4)).toBe(false);
  });

  it("holds likewise with what is in view above it", () => {
    expect([0, 1, 2, 3, 4].map((seen) => holds(3, 1, seen))).toEqual([
      false,
      true,
      true,
      false,
      false,
    ]);
  });

  it("holds as a heading comes between it and what was in view", () => {
    const there = { ...went(1), nearest: 0, rest: headings[3] };
    const without = headings.filter((_, i) => i !== 2);
    const at = { scrolled: 4175 };
    expect(keepPin(there, { ...at, seen: 2, headings: without })).toBe(there);
    expect(keepPin(there, { ...at, seen: 3, headings })).toBe(there);
  });
});
