import { describe, expect, it } from "vitest";
import type { HomeView, MemoryEntryView } from "../../wasm/lexe_bot_wasm.js";
import {
  changedLine,
  clearDialog,
  count,
  daysLine,
  deleteDialog,
} from "./memory";

describe("a memory's count", () => {
  it("shows from 80% of the limit, and past it by how much", () => {
    expect(count(79, 100)).toBeNull();
    expect(count(80, 100)).toEqual({ line: "80 of 100", over: false });
    expect(count(8_000, 8_000)).toEqual({
      line: "8,000 of 8,000",
      over: false,
    });
    expect(count(9_234, 8_000)).toEqual({
      line: "9,234 of 8,000, 1,234 over",
      over: true,
    });
  });
});

describe("a note's days", () => {
  const line = (
    recorded: number | null,
    last_came_up: number | null,
    zone: string,
  ) => {
    const note: MemoryEntryView = { id: "n", text: "", recorded, last_came_up };
    return daysLine(note, zone);
  };
  const added = Date.UTC(2026, 2, 2, 12);
  const cameUp = Date.UTC(2026, 2, 14, 12);

  it("are when it was added and when it last came up", () => {
    expect(line(added, cameUp, "UTC")).toBe(
      "Added Mar 2, 2026 · Last came up Mar 14, 2026",
    );
    expect(line(added, null, "UTC")).toBe("Added Mar 2, 2026");
    expect(line(null, cameUp, "UTC")).toBe("Last came up Mar 14, 2026");
    expect(line(null, null, "UTC")).toBeNull();
  });

  it("are one where both are the same day in the time zone", () => {
    expect(line(added, added, "UTC")).toBe("Added Mar 2, 2026");
    // Across midnight in UTC, but not in Chicago.
    const before = Date.UTC(2026, 2, 2, 23);
    const after = Date.UTC(2026, 2, 3, 1);
    expect(line(before, after, "America/Chicago")).toBe("Added Mar 2, 2026");
    expect(line(before, after, "UTC")).toBe(
      "Added Mar 2, 2026 · Last came up Mar 3, 2026",
    );
  });
});

describe("who changed a memory", () => {
  const now = new Date(2026, 10, 26, 15).getTime();
  const morning = new Date(2026, 10, 26, 9, 14).getTime();
  const before = new Date(2026, 10, 12, 9, 14).getTime();

  it("is the agent or the user, at a time as the chat says one", () => {
    expect(changedLine({ by: "agent", at: morning }, now)).toBe(
      "Changed by your agent at 9:14 AM",
    );
    expect(changedLine({ by: "user", at: before }, now)).toBe(
      "Changed by you at Nov 12, 9:14 AM",
    );
  });

  it("is nothing before anyone wrote it", () => {
    expect(changedLine(null, now)).toBeNull();
  });
});

describe("the question before a clear", () => {
  const home = { name: "Cloud" } as HomeView;
  const body = "New chats on Cloud start without the memory.";

  it("says the earlier versions are erased only while lexe.bot erases notes", () => {
    expect(clearDialog(home, true)).toEqual({
      title: "Clear what your agent remembers on Cloud?",
      body:
        `${body} The memory's earlier versions are erased from your devices ` +
        "and our servers. Clearing can't be undone. Chats you already have " +
        "keep what they started with.",
      confirmLabel: "Clear",
    });
    expect(clearDialog(home, false).body).toBe(body);
  });
});

describe("the question before a note's delete", () => {
  const home = { name: "Cloud" } as HomeView;
  const body = "New chats on Cloud start without it.";

  it("says the note is erased only while lexe.bot erases notes", () => {
    expect(deleteDialog(home, true)).toEqual({
      title: "Delete this memory?",
      body:
        `${body} The memory is erased from your devices and our servers. ` +
        "Deleting can't be undone. Chats you already have keep what they " +
        "started with.",
      confirmLabel: "Delete",
    });
    expect(deleteDialog(home, false).body).toBe(body);
  });
});
