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

describe("the copies of files", () => {
  it("are sized in Settings, among the device's, as the core keeps them", async () => {
    const { target, text, shows, views, flushSync } = await startApp(
      "signed_in",
      "/settings/device",
    );
    await shows("Copies of files");
    expect(text()).toContain(
      "Files you open on Cloud stay on this device, so that they open while " +
        "Cloud sleeps. When the copies run out of room, the files opened " +
        "longest ago are removed first.",
    );
    const choices = () =>
      [...target.querySelectorAll<HTMLInputElement>("[name=file-cache]")].map(
        (input) => ({ input, label: input.parentElement?.textContent?.trim() }),
      );
    expect(choices().map((c) => c.label)).toEqual([
      "Off",
      "100 MB",
      "500 MB",
      "1 GB",
    ]);
    const checked = () => choices().find((c) => c.input.checked)?.label;
    expect(checked()).toBe("100 MB");

    choices()[0].input.click();
    const cache = () =>
      views.session?.kind === "ready" && views.session.account.file_cache;
    await until(() => expect(cache()).toBe("off"));
    flushSync();
    expect(checked()).toBe("Off");
  });
});
