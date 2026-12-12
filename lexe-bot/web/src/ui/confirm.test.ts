// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { confirmDialog } from "./confirm";

afterEach(() => document.body.replaceChildren());

/** A confirmation, open; its answer to come. */
function ask() {
  const answer = confirmDialog({ title: "Delete it?", confirmLabel: "Delete" });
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
