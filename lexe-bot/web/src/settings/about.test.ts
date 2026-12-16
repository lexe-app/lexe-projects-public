import { describe, expect, it } from "vitest";
import {
  agentChanged,
  city,
  nameCount,
  nameLen,
  oneLine,
  REGIONS,
  ZONES,
} from "./about";

describe("a time zone", () => {
  it("is shown by its city, the region left out", () => {
    expect(city("America/New_York")).toBe("New York");
    expect(city("America/Argentina/Buenos_Aires")).toBe(
      "Buenos Aires, Argentina",
    );
    expect(city("UTC")).toBe("UTC");
  });

  it("is listed under its region", () => {
    expect(ZONES).toContain("America/New_York");
    expect(REGIONS.get("America")).toContain("America/New_York");
    expect(REGIONS.get("Europe")).toContain("Europe/Berlin");
  });
});

describe("a name", () => {
  it("is kept on one line, and counted in characters", () => {
    expect(oneLine("  Robert \t Lee ")).toBe("Robert Lee");
    expect(nameLen("  Robert \t Lee ")).toBe(10);
    expect(nameLen("Zoë")).toBe(3);
    expect(nameLen("🫖")).toBe(1);
  });

  it("shows its count from 80% of the limit, and past it by how much", () => {
    expect(nameCount("a".repeat(47), 60)).toBeNull();
    expect(nameCount("a".repeat(48), 60)).toEqual({
      line: "48 of 60",
      over: false,
    });
    expect(nameCount("a".repeat(61), 60)).toEqual({
      line: "61 of 60, 1 over",
      over: true,
    });
  });
});

describe("the agent's change", () => {
  const now = new Date(2026, 10, 26, 18).getTime();
  const afternoon = new Date(2026, 10, 26, 15, 12).getTime();
  const before = new Date(2026, 10, 12, 9, 14).getTime();

  it("says when, today by its time", () => {
    expect(agentChanged("time zone", { by: "agent", at: afternoon }, now)).toBe(
      "Your agent changed the time zone today at 3:12 PM.",
    );
    expect(agentChanged("name", { by: "agent", at: before }, now)).toBe(
      "Your agent changed the name on Nov 12, 9:14 AM.",
    );
  });

  it("is nothing if the user changed it, or no one did", () => {
    expect(agentChanged("name", { by: "user", at: afternoon }, now)).toBeNull();
    expect(agentChanged("name", null, now)).toBeNull();
  });
});
