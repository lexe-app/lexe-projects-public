// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { confirmDialog } from "./confirm";

afterEach(() => document.body.replaceChildren());

/** A confirmation, open; its answer to come. */
function ask(settled?: Promise<boolean>) {
  const title = "Delete it?";
  const answer = confirmDialog({ title, confirmLabel: "Delete", settled });
  flushSync();
  const dialog = document.querySelector("dialog")!;
  const button = (name: string) =>
    [...dialog.querySelectorAll("button")].find(
      (b) => b.textContent?.trim() === name,
    )!;
  return { answer, dialog, button };
}

describe("a confirmation", () => {
  it("says yes with its act alone", async () => {
    const { answer, button } = ask();
    button("Delete").click();
    expect(await answer).toBe(true);
    expect(document.querySelector("dialog")).toBeNull();
  });

  it("closes with the answer given in the user's place", async () => {
    for (const settled of [true, false]) {
      const { answer } = ask(Promise.resolve(settled));
      expect(document.querySelector("dialog")).not.toBeNull();
      expect(await answer).toBe(settled);
      expect(document.querySelector("dialog")).toBeNull();
    }
  });

  it("keeps the user's answer if it came first", async () => {
    const { promise, resolve } = Promise.withResolvers<boolean>();
    const { answer, button } = ask(promise);
    button("Cancel").click();
    resolve(true);
    expect(await answer).toBe(false);
    expect(document.querySelector("dialog")).toBeNull();
  });

  it("says no to Cancel, a click outside and Back", async () => {
    const cancel = ask();
    cancel.button("Cancel").click();
    expect(await cancel.answer).toBe(false);

    // A click on the backdrop targets the dialog itself.
    const outside = ask();
    outside.dialog.click();
    expect(await outside.answer).toBe(false);

    const back = ask();
    window.dispatchEvent(new PopStateEvent("popstate"));
    expect(await back.answer).toBe(false);
    expect(document.querySelector("dialog")).toBeNull();
  });
});
