import { describe, expect, it } from "vitest";
import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { entries, inView, keepPin, type Shown } from "./sections";

const homes = [
  { id: "cloud", kind: "cloud", name: "Cloud" },
  { id: "laptop", kind: "machine", name: "Work laptop" },
] as HomeView[];

const all: Shown = { settings: true, away: true, notifications: true };
const none: Shown = { settings: false, away: false, notifications: false };

describe("the nav's entries", () => {
  const labels = (shown: Shown, of: HomeView[]) =>
    entries(shown, of).map((entry) => [
      entry.label,
      entry.under?.map((under) => under.label),
    ]);
  const signIn = ["Account number", "Email", "Password", "Recovery code"];

  it("are the sections in the page's order, each with its cards or homes under it", () => {
    expect(labels(all, homes)).toEqual([
      ["Sign-in", signIn],
      ["About you", undefined],
      [
        "Agent",
        ["Model for new chats", "Approvals", "While you're away", "Memory"],
      ],
      ["Homes", ["Cloud", "Work laptop"]],
      ["Verification", undefined],
      [
        "This device",
        ["Appearance", "Notifications", "Copies of files", "Lock and sign out"],
      ],
      ["Delete account", undefined],
    ]);
  });

  it("are without About you, Agent and Verification until the settings come", () => {
    expect(labels({ ...all, settings: false }, [])).toEqual([
      ["Sign-in", signIn],
      ["Homes", []],
      [
        "This device",
        ["Appearance", "Notifications", "Copies of files", "Lock and sign out"],
      ],
      ["Delete account", undefined],
    ]);
  });

  it("are without the cards that don't show", () => {
    const under = (shown: Shown, section: string) =>
      new Map(labels(shown, []) as [string, string[]][]).get(section);
    expect(under({ ...all, away: false }, "Agent")).toEqual([
      "Model for new chats",
      "Approvals",
      "Memory",
    ]);
    expect(under({ ...all, notifications: false }, "This device")).toEqual([
      "Appearance",
      "Copies of files",
      "Lock and sign out",
    ]);
  });

  it("show Sign-in's and its cards' icons, and a home's by its kind", () => {
    const icons = entries(none, homes).map((entry) => [
      entry.icon,
      entry.under?.map((under) => under.icon),
    ]);
    expect(icons.slice(0, 2)).toEqual([
      ["log-in", ["id-card", "mail", "lock", "key"]],
      ["house", ["cloud", "laptop"]],
    ]);
  });

  it("go to each card of Sign-in by the id of its title", () => {
    const [signIn] = entries(all, homes);
    expect(signIn.id).toBe("sign-in-title");
    expect(signIn.under?.map((card) => card.id)).toEqual([
      "account-title",
      "email-title",
      "password-title",
      "recovery-title",
    ]);
  });

  it("go to each home by its id, which a rename keeps", () => {
    const renamed = [{ id: "laptop", name: "Desk" }] as HomeView[];
    const [before, after] = [homes, renamed].map(
      (of) => entries(all, of).find((entry) => entry.label === "Homes")!.under!,
    );
    expect(before[1].id).toBe(after[0].id);
    expect(after[0].label).toBe("Desk");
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
