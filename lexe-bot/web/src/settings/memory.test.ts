import { describe, expect, it } from "vitest";
import { changedLine, memoryCount, memoryLen } from "./memory";

describe("a memory's count", () => {
  it("measures bytes, as the core does", () => {
    expect(memoryLen("tea")).toBe(3);
    expect(memoryLen("thé")).toBe(4);
    expect(memoryLen("🫖")).toBe(4);
  });

  it("shows from 80% of the limit, and past it by how much", () => {
    expect(memoryCount("a".repeat(79), 100)).toBeNull();
    expect(memoryCount("a".repeat(80), 100)).toEqual({
      line: "80 of 100",
      over: false,
    });
    expect(memoryCount("a".repeat(8_000), 8_000)).toEqual({
      line: "8,000 of 8,000",
      over: false,
    });
    expect(memoryCount("a".repeat(9_234), 8_000)).toEqual({
      line: "9,234 of 8,000, 1,234 over",
      over: true,
    });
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
