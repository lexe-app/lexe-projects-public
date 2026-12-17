// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

describe("the plan's renewal, on the fake", () => {
  beforeEach(() => vi.resetModules());

  /** The renewal's switch, once it shows. */
  async function renewal(target: HTMLElement) {
    let toggle: HTMLInputElement | null = null;
    await until(() => {
      toggle = target.querySelector<HTMLInputElement>("[role=switch]");
      expect(toggle).not.toBeNull();
    });
    return toggle as unknown as HTMLInputElement;
  }

  it("turns off and on", { timeout: 30_000 }, async () => {
    const { target, shows } = await startApp("signed_in", "/credits");
    await shows("Renews on");
    const toggle = await renewal(target);
    toggle.click();
    // No dialog: the plan runs until its end, then ends.
    expect(document.querySelector("dialog")).toBeNull();
    await shows("Ends on");
    await until(() => expect(toggle.getAttribute("aria-disabled")).toBeNull());
    toggle.click();
    await shows("Renews on");
  });

  it("ends a due plan at once, once confirmed", {
    timeout: 30_000,
  }, async () => {
    const { target, shows, flushSync } = await startApp("plan_due", "/credits");
    const toggle = await renewal(target);
    toggle.click();
    let dialog: HTMLDialogElement | null = null;
    await until(() => {
      dialog = document.querySelector("dialog");
      expect(dialog?.textContent).toContain("End the plan now?");
    });
    const confirm = (
      dialog as unknown as HTMLDialogElement
    ).querySelector<HTMLButtonElement>("button:not(.ghost)");
    confirm?.click();
    flushSync();
    await shows("Your plan ended on");
  });

  it("says why nothing can turn it on", { timeout: 30_000 }, async () => {
    const { target, shows } = await startApp("resume_refused", "/credits");
    await shows("Ends on");
    (await renewal(target)).click();
    // The core's words, in a toast; the plan then has nothing to renew it.
    await until(() =>
      expect(document.body.textContent).toContain(
        "Nothing can renew this plan",
      ),
    );
    await shows("Paid until");
  });
});
