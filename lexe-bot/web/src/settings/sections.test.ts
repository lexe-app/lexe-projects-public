import { describe, expect, it } from "vitest";
import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { entries, homeTitle, inView, keepPin } from "./sections";

describe("the nav's entries", () => {
  const listed = (settings: boolean) =>
    entries(settings).map(({ id, icon, label }) => [label, icon, id]);

  it("are the five sections, in the page's order", () => {
    expect(listed(true)).toEqual([
      ["Account", "user", "account-title"],
      ["Agent", "bot", "agent-title"],
      ["Homes", "house", "homes-title"],
      ["This device", "monitor", "device-title"],
      ["Verification", "shield-check", "verification-title"],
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

describe("a home's name", () => {
  it("has the home's id, which a rename keeps", () => {
    const [before, after] = ["Work laptop", "Desk"].map((name) =>
      homeTitle({ id: "laptop", name } as HomeView),
    );
    expect(before).toBe("home-laptop-title");
    expect(after).toBe(before);
  });
});

describe("the entry in view", () => {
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
