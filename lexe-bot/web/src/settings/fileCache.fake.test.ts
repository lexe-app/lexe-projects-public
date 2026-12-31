// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

beforeEach(() => {
  vi.resetModules();
});

const WHY =
  "Files you open on Cloud can be kept on this device, so that they open " +
  "while Cloud sleeps. Choose how much room they may take.";
const ROOM =
  "When they need more, the files opened longest ago are removed first.";

describe("the files kept on this device", () => {
  it("are given room in Settings, among the device's, as the core keeps it", {
    timeout: 30_000,
  }, async () => {
    const { target, shows, views, flushSync } = await startApp(
      "signed_in",
      "/settings?detail=copies_of_files",
    );
    await shows("Copies of files");
    const words = (e: Element | null | undefined) =>
      e?.textContent?.replace(/\s+/g, " ").trim();
    const inputs = [
      ...target.querySelectorAll<HTMLInputElement>("[name=file-cache]"),
    ];
    const label = (input?: HTMLInputElement) => words(input?.parentElement);
    expect(inputs.map(label)).toEqual([
      "None",
      "Up to 100 MB",
      "Up to 500 MB",
      "Up to 1 GB",
    ]);

    const group = inputs[0].closest("fieldset");
    const named = (attribute: string) =>
      group
        ?.getAttribute(attribute)
        ?.split(" ")
        .map((id) => words(document.getElementById(id)));
    const hints = () =>
      [...(group?.querySelectorAll(".hint") ?? [])].map(words);
    const checked = () => label(inputs.find((input) => input.checked));
    const cache = () =>
      views.session?.kind === "ready" && views.session.account.file_cache;

    expect(group?.getAttribute("aria-label")).toBe("Copies of files");
    expect(checked()).toBe("Up to 100 MB");
    expect(hints()).toEqual([WHY, ROOM]);
    expect(named("aria-describedby")).toEqual([WHY, ROOM]);

    for (const [i, size] of ["off", "mb100", "mb500", "gb1"].entries()) {
      inputs[i].click();
      await until(() => expect(cache()).toBe(size));
      flushSync();
      expect(checked()).toBe(label(inputs[i]));
      const said = size === "off" ? [WHY] : [WHY, ROOM];
      expect(hints()).toEqual(said);
      expect(named("aria-describedby")).toEqual(said);
    }
  });
});
