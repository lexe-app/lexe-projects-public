import { describe, expect, it, vi } from "vitest";
import { BlankTab } from "./tab";

/** A tab as a browser opens one, which records where it goes. */
function fakeTab() {
  return {
    opener: {} as unknown,
    closed: false,
    location: { href: "about:blank" },
    close() {
      this.closed = true;
    },
  };
}

describe("BlankTab", () => {
  it("opens a blank tab on the click, then the page in it", () => {
    const tab = fakeTab();
    const open = vi.fn(() => tab as unknown as Window);
    const stripe = new BlankTab(open);
    stripe.start();
    expect(open).toHaveBeenCalledWith("about:blank");
    expect(tab.opener).toBeNull();
    expect(stripe.go("https://checkout.invalid/pay/1")).toBe(true);
    expect(tab.location.href).toBe("https://checkout.invalid/pay/1");
    // Once: a later page needs a later click.
    expect(stripe.go("https://checkout.invalid/pay/2")).toBe(false);
    expect(tab.location.href).toBe("https://checkout.invalid/pay/1");
  });

  it("leaves the link to a tab that was blocked or closed", () => {
    const blocked = new BlankTab(() => null);
    blocked.start();
    expect(blocked.go("https://portal.invalid/")).toBe(false);

    const tab = fakeTab();
    const closed = new BlankTab(() => tab as unknown as Window);
    closed.start();
    tab.closed = true;
    expect(closed.go("https://portal.invalid/")).toBe(false);
  });

  it("closes the blank tab of a page that won't come", () => {
    const tab = fakeTab();
    const stripe = new BlankTab(() => tab as unknown as Window);
    stripe.start();
    stripe.drop();
    expect(tab.closed).toBe(true);
    expect(stripe.go("https://checkout.invalid/pay/1")).toBe(false);
  });
});
