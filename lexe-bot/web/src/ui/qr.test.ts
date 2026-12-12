import { describe, expect, it } from "vitest";
import { QUIET_ZONE, qrPath } from "./qr";

describe("qrPath", () => {
  it("draws each run of dark modules along a row, inside the quiet zone", () => {
    // Row 0: dark, dark, light; row 1: light, light, dark; row 2: dark.
    const dark = [true, true, false, false, false, true, true, false, false];
    expect(QUIET_ZONE).toBe(4);
    expect(qrPath({ size: 3, dark })).toBe(
      "M4 4h2v1h-2z" + "M6 5h1v1h-1z" + "M4 6h1v1h-1z",
    );
  });

  it("draws nothing of a code with no dark modules", () => {
    expect(qrPath({ size: 2, dark: [false, false, false, false] })).toBe("");
  });
});
