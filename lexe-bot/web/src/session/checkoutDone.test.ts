// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { render } from "../test/mount.svelte";
import CheckoutDone from "./CheckoutDone.svelte";

const ASKS = "You can close this tab and go back to lexe.bot.";

afterEach(() => vi.restoreAllMocks());

/** The done page, in a tab whose history holds `pages`. */
function done(pages: number) {
  vi.spyOn(history, "length", "get").mockReturnValue(pages);
  const close = vi.spyOn(window, "close").mockImplementation(() => {});
  return { close, ...render(CheckoutDone, {}) };
}

describe("back from Stripe", () => {
  it("closes the tab that went there, else asks", () => {
    const { close, lines } = done(2);
    expect(close).toHaveBeenCalledOnce();
    expect(lines()).toContain(ASKS);
  });

  it("leaves a tab whose history is this page alone", () => {
    const { close, lines } = done(1);
    expect(close).not.toHaveBeenCalled();
    expect(lines()).toContain(ASKS);
  });
});
