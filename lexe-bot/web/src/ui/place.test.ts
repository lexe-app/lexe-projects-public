import { describe, expect, it } from "vitest";
import { shiftInside } from "./place";

describe("shiftInside", () => {
  it("leaves a popup in the page where it is, in the margin too", () => {
    expect(shiftInside({ left: 57, right: 333 }, 360, 16)).toBe(0);
    expect(shiftInside({ left: 57, right: 355 }, 360, 16)).toBe(0);
  });

  it("moves one past the right edge left, to the margin", () => {
    expect(shiftInside({ left: 57, right: 366 }, 360, 16)).toBe(-22);
  });

  it("moves one past the left edge right, to the margin", () => {
    expect(shiftInside({ left: -40, right: 200 }, 360, 16)).toBe(56);
  });

  it("keeps the left edge of one wider than the page in", () => {
    expect(shiftInside({ left: 57, right: 457 }, 320, 16)).toBe(-41);
  });
});
