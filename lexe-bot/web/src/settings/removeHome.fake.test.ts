// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp, until } from "../test/app";

vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient: () => new Promise(() => {}),
}));

const name = "Work laptop";
const removed = `${name} removed.`;
const error = "lexe.bot couldn't remove the computer. Try again.";

async function open(scenario: "signed_in" | "delete_fails", direct = false) {
  const app = await startApp(scenario, "/settings");
  await until(() => {
    app.flushSync();
    expect(app.views.homes.some((home) => home.name === name)).toBe(true);
    expect(app.target.querySelector(".overview")?.textContent).toContain(name);
  });
  const home = app.views.homes.find((home) => home.name === name)!;
  const row = () => document.getElementById(`home/${home.id}`);
  if (direct) {
    const { navigate } = await import("../lib/router.svelte");
    const link = row() as HTMLAnchorElement;
    navigate(link.pathname + link.search, { replace: true });
  } else {
    row()!.click();
  }
  await app.shows("Remove this home");
  app.click("Remove this home");
  await app.shows(`Remove ${name}?`);
  const dialog = () => app.target.querySelector("dialog[open]");
  const remove = () => {
    app.fill("dialog input", name);
    app.click("Remove");
  };
  return { ...app, home, row, dialog, remove };
}

describe("removing a home from Settings", () => {
  beforeEach(() => vi.resetModules());

  it.each([false, true])(
    "returns to the list and announces success after removal (direct link: %s)",
    async (direct) => {
      const app = await open("signed_in", direct);
      app.remove();
      await until(() => {
        app.flushSync();
        const heading = app.target.querySelector(".overview h1");
        expect(heading?.textContent?.trim()).toBe("Settings");
        expect(document.activeElement).toBe(heading);
        expect(app.row()).toBeNull();
        expect(app.dialog()).toBeNull();
        expect(
          app.target.querySelector(".sr-only[role=status]")?.textContent,
        ).toBe(removed);
      });
    },
  );

  it("keeps the confirmation open after removal fails", async () => {
    const app = await open("delete_fails");
    app.remove();
    await until(() => {
      app.flushSync();
      expect(
        app.dialog()?.querySelector("[role=alert]")?.textContent,
      ).toContain(error);
    });
    expect(app.target.querySelector(".detail h1")?.textContent).toBe(name);
    expect(
      app.dialog()?.querySelector<HTMLButtonElement>("[type=submit]")?.disabled,
    ).toBe(false);
  });

  it("keeps the detail open after a home is removed elsewhere", async () => {
    const app = await open("signed_in");
    app.dispatch({ kind: "delete_home", home: app.home.id, name });
    await app.shows("This setting is unavailable.");
    expect(app.target.querySelector(".detail h1")?.textContent).toBe(
      "Setting unavailable",
    );
    expect(app.dialog()).toBeNull();
  });
});
