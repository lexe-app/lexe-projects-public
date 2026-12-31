// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { BOX, boxEditable } from "../test/box";
import { startFake } from "../test/fake";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 5 });
const words = (e: Element | null | undefined) =>
  e?.textContent?.replace(/\s+/g, " ").trim();

const TITLE = "This computer's disk is almost full";
const BODY =
  "37 GB of 40 GB is used. Once the disk is full, commands fail and files " +
  "can't be saved. Ask the agent to delete files you don't need.";

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
});

/** The app on the fake's `scenario` at `path`, once its homes show. */
async function start(scenario: FakeScenario, path: string) {
  vi.resetModules();
  history.replaceState(null, "", path);
  const { views } = await startFake(scenario);
  const { navigate } = await import("../lib/router.svelte");
  const { detailPath } = await import("../settings/places");
  // The app, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const App = (await import("../App.svelte")).default;
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(App, { target });
  unmountApp = () => unmount(app);
  await until(() => {
    flushSync();
    expect(views.homes).toHaveLength(2);
    if (path === "/")
      expect(target.querySelectorAll(".sidebar .home")).toHaveLength(2);
    else expect(target.querySelector(".overview")).not.toBeNull();
  });

  const cloud = () => views.homes.find((home) => home.name === "Cloud")!;
  const card = () => target.querySelector<HTMLElement>(".detail .home")!;
  const open = (name: string) => {
    const home = views.homes.find((home) => home.name === name)!;
    navigate(detailPath(`home/${home.id}`));
    flushSync();
  };
  return { views, target, flushSync, cloud, card, open };
}

describe("a cloud home's disk, on the fake", () => {
  it("is a row in its card in Settings: how full, in words and a bar", {
    timeout: 30_000,
  }, async () => {
    const { target, cloud, card, open } = await start(
      "disk_third_used",
      "/settings/homes",
    );
    open("Cloud");
    await until(() => expect(card()?.querySelector(".disk")).not.toBeNull());
    const disk = card().querySelector(".disk")!;
    expect(disk.id).toBe(`disk-${cloud().id}`);
    expect(words(disk.querySelector(".usage"))).toBe(
      "Disk 13 GB of 40 GB used",
    );

    // The bar, filled to the share used, in the accent's tone.
    const bar = disk.querySelector<HTMLElement>("[role=progressbar]")!;
    expect(bar.classList.contains("meter")).toBe(true);
    expect(bar.classList.contains("warn")).toBe(false);
    expect(bar.getAttribute("aria-valuetext")).toBe("13 GB of 40 GB used");
    expect(Number(bar.getAttribute("aria-valuenow"))).toBeCloseTo(0.325);
    const fill = bar.querySelector<HTMLElement>("span")!;
    expect(Number.parseFloat(fill.style.width)).toBeCloseTo(32.5);

    // No warning short of almost full, and no disk for a machine home.
    expect(disk.querySelector(".callout")).toBeNull();
    expect(target.querySelector(".sidebar .notice")).toBeNull();
    open("Work laptop");
    expect(card().querySelector(".disk")).toBeNull();
  });

  it("warns beside the row once almost full, in a warning's tone", {
    timeout: 30_000,
  }, async () => {
    const { card, open } = await start("disk_almost_full", "/settings/homes");
    open("Cloud");
    await until(() => expect(card()?.querySelector(".disk")).not.toBeNull());
    const disk = card().querySelector(".disk")!;
    expect(words(disk.querySelector(".usage"))).toBe(
      "Disk 37 GB of 40 GB used",
    );
    const bar = disk.querySelector(".meter")!;
    expect(bar.classList.contains("warn")).toBe(true);

    const warning = disk.querySelector(".callout")!;
    expect([...warning.classList]).toEqual(
      expect.arrayContaining(["callout", "warn"]),
    );
    expect(warning.classList.contains("bad")).toBe(false);
    expect([...warning.querySelectorAll("p")].map(words)).toEqual([
      TITLE,
      BODY,
    ]);
  });

  it("warns under its home in the sidebar, and leads to the row", {
    timeout: 30_000,
  }, async () => {
    const { target, flushSync, cloud } = await start("disk_almost_full", "/");
    const home = (name: string) =>
      [...target.querySelectorAll(".sidebar .home")].find(
        (row) => words(row.querySelector(".home-name")) === name,
      )!;
    await until(() => {
      flushSync();
      expect(home("Cloud").querySelector(".notice a")).not.toBeNull();
    });

    // The title alone, in a warning's tone, under the home.
    const link = home("Cloud").querySelector<HTMLElement>(".notice a")!;
    expect(words(link)).toBe(TITLE);
    expect([...link.classList]).toEqual(
      expect.arrayContaining(["callout", "warn"]),
    );
    expect(home("Work laptop").querySelector(".notice")).toBeNull();

    // A chat says nothing of it, and takes a message as ever.
    const page = target.querySelector(".chat-page")!;
    await until(() => {
      flushSync();
      expect(page.querySelector(BOX)).not.toBeNull();
    });
    expect(page.textContent).not.toMatch(/disk/i);
    expect(boxEditable(page.querySelector(BOX)!)).toBe(true);
    expect(target.querySelector(".toast")).toBeNull();

    // Pressed, it goes to the disk's row in Settings.
    link.click();
    await until(() => {
      flushSync();
      expect(location.pathname + location.search).toBe(
        `/settings?detail=home%2F${cloud().id}&action=disk-${cloud().id}`,
      );
      expect(document.activeElement?.id).toBe(`disk-${cloud().id}`);
    });
    expect(words(document.activeElement?.querySelector(".usage"))).toBe(
      "Disk 37 GB of 40 GB used",
    );
  });

  it("draws nothing until it is measured", { timeout: 30_000 }, async () => {
    const { views, target, flushSync } = await start(
      "signed_in",
      "/settings/homes",
    );
    await until(() => {
      flushSync();
      expect(target.querySelectorAll("main [id^='home/']")).toHaveLength(2);
    });
    expect(views.homes.map((home) => home.disk)).toEqual([null, null]);
    expect(target.querySelector(".disk, .meter, .notice")).toBeNull();
    expect(target.textContent).not.toContain("Disk");
  });
});
