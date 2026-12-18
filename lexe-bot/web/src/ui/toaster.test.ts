// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { render } from "../test/mount.svelte";
import Toaster from "./Toaster.svelte";
import { toast, toasts } from "./toast.svelte";

afterEach(() => {
  toasts.splice(0);
  Reflect.deleteProperty(HTMLElement.prototype, "hidePopover");
  Reflect.deleteProperty(HTMLElement.prototype, "showPopover");
});

/** The browser's popover methods, which happy-dom lacks, as stubs. */
function stubPopovers() {
  const hide = vi.fn();
  const show = vi.fn();
  Object.assign(HTMLElement.prototype, {
    hidePopover: hide,
    showPopover: show,
  });
  return { hide, show };
}

/** The toaster, and its element. */
function mount() {
  const shown = render(Toaster, {});
  const toaster = shown.target.querySelector("[aria-label=Notifications]");
  return { ...shown, toaster };
}

describe("a toast's action", () => {
  it("runs once its button is pressed, and closes the toast", () => {
    const { click, text } = mount();
    const run = vi.fn();
    toast({ message: "Moved to Trash", action: { label: "Undo", run } });
    flushSync();
    expect(text()).toContain("Moved to Trash");

    click("Undo");
    expect(run).toHaveBeenCalledOnce();
    expect(toasts).toEqual([]);
  });

  it("shows its toast longer", () => {
    toast({ message: "Copied" });
    toast({ message: "Moved", action: { label: "Undo", run: () => {} } });
    expect(toasts.map((t) => t.timeoutMs)).toEqual([4000, 8000]);
  });
});

describe("the toaster, over a modal dialog", () => {
  it("is shown again, uppermost, as a toast arrives", () => {
    const { hide, show } = stubPopovers();
    const { toaster } = mount();
    expect(show).not.toHaveBeenCalled();

    toast({ message: "Copied", tone: "success" });
    flushSync();
    expect(hide.mock.contexts).toEqual([toaster]);
    expect(show.mock.contexts).toEqual([toaster]);
    // Showing a shown popover leaves it where it was in the top layer.
    expect(hide.mock.invocationCallOrder[0]).toBeLessThan(
      show.mock.invocationCallOrder[0],
    );
  });

  it("is shown again as a dialog opens over a toast", async () => {
    const { show } = stubPopovers();
    const { toaster } = mount();
    toast({ message: "Copied", tone: "success" });
    flushSync();
    show.mockClear();

    document.body.appendChild(document.createElement("dialog")).showModal();
    await vi.waitFor(() => expect(show.mock.contexts).toEqual([toaster]));
  });

  it("shows toasts where the browser has no popovers", async () => {
    const { text } = mount();
    toast({ message: "Copied", tone: "success" });
    flushSync();
    document.body.appendChild(document.createElement("dialog")).showModal();
    await new Promise((resolve) => setTimeout(resolve));
    expect(text()).toContain("Copied");
  });
});
