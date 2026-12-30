// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";
import { type FilesPlace, folderPlace, placePath } from "../lib/router.svelte";
import { startFake } from "../test/fake";
import { render } from "../test/mount.svelte";
import FilesBrowser from "./FilesBrowser.svelte";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });

describe("the file browser, on the fake", () => {
  it("moves through its owner's go, the address and history untouched", {
    timeout: 30_000,
  }, async () => {
    const { views } = await startFake("connections_none");
    await until(() => expect(views.homes.length).toBeGreaterThan(0));
    const home = views.homes.find((h) => h.selected)!.id;
    const address = location.href;
    const steps = history.length;

    // An owner that keeps the place itself.
    const asked: FilesPlace[] = [];
    const shown = render(FilesBrowser, {
      place: folderPlace(home, "companies"),
      go: (place: FilesPlace) => {
        asked.push(place);
        shown.set({ place });
      },
      href: placePath,
      guardLeaving: () => {},
    });
    const entries = () =>
      [...shown.target.querySelectorAll(".entries .name")].map(
        (e) => e.textContent,
      );
    await until(() => expect(entries()).toContain("acme"));

    // Into a folder by its entry, and out again by the path's crumb.
    shown.click("acme");
    await until(() => expect(entries()).toContain("brief.md"));
    shown.click("companies");
    await until(() => expect(entries()).toContain("acme"));

    expect(asked).toEqual([
      folderPlace(home, "companies/acme"),
      folderPlace(home, "companies"),
    ]);
    expect(location.href).toBe(address);
    expect(history.length).toBe(steps);
  });
});
