import { describe, expect, it, vi } from "vitest";
import { fiveClicks } from "./fiveClicks";

describe("fiveClicks", () => {
  it("opens once five clicks land within two seconds", () => {
    const open = vi.fn();
    const click = fiveClicks(open);
    for (const at of [0, 500, 1000, 1500]) click(at);
    expect(open).not.toHaveBeenCalled();
    click(2000);
    expect(open).toHaveBeenCalledOnce();

    // The five that opened it count no more.
    click(2100);
    expect(open).toHaveBeenCalledOnce();
  });

  it("counts the last five, so slow clicks open nothing", () => {
    const open = vi.fn();
    const click = fiveClicks(open);
    for (const at of [0, 600, 1200, 1800, 2400]) click(at);
    expect(open).not.toHaveBeenCalled();
    // The last five now span two seconds.
    click(2600);
    expect(open).toHaveBeenCalledOnce();
  });
});
