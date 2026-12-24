// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../test/app";
import { computerCommands } from "./addComputer";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

/** A computer's link on the fake, whose secret is any 16 bytes. */
const LINK = `/add#${"A".repeat(22)}`;

describe("adding a computer, on the fake", () => {
  beforeEach(() => vi.resetModules());
  afterEach(() => sessionStorage.clear());

  it("takes the link from the address", { timeout: 30_000 }, async () => {
    const { shows, click, text } = await startApp("signed_in", LINK);
    expect(location.hash).toBe("");
    await shows("Add this computer to your account?");
    expect(text()).toContain("Studio desktop");
    expect(text()).toContain(
      "A computer you add can read your chats and act as your agent. Add " +
        "only a computer that you are setting up right now.",
    );

    click("Add this computer");
    await shows("Now look at the computer, which shows your account number,");
    await shows("Added Studio desktop.");

    click("Done");
    expect(location.pathname).toBe("/settings/homes");
  });

  it("says to open the link again after a reload", async () => {
    const first = await startApp("signed_in", LINK);
    await first.shows("Add this computer to your account?");
    first.unload();
    vi.resetModules();

    const { shows } = await startApp("signed_in", "/add");
    await shows("This page reloaded, so open the link again.");
  });

  it("says what adding and pairing are before the steps", async () => {
    const { shows, text } = await startApp("signed_in", "/add");
    await shows("On the computer, run:");
    const said = text().replace(/\s+/g, " ");
    expect(said).toContain(
      "Adding a computer links the computer to your account",
    );
    expect(said).toContain(
      "Pairing lets one of your devices use that computer",
    );
    expect(said.indexOf("Pairing lets")).toBeLessThan(
      said.indexOf("On the computer, run:"),
    );
  });

  it("shows the steps, and ends a pasted link that isn't one", async () => {
    const { shows, fill, submit, text } = await startApp("signed_in", "/add");
    await shows("On the computer, run:");
    expect(text()).toContain(
      `curl -fsSL ${location.origin}/releases/install.sh | sh`,
    );
    const login = `lexebot login --backend ${location.origin}`;
    expect(text()).toContain(login);
    expect(text()).not.toContain("This page reloaded");

    fill("input", "https://lexe.bot/add#not-a-secret");
    submit();
    await shows(
      `This link is invalid or has expired. Run ${login} again on the ` +
        "computer.",
    );
  });

  it("names the backend to log in to, as the installer does", () => {
    for (const origin of ["https://staging.lexe.bot", "https://app.lexe.bot"]) {
      expect(computerCommands(origin)).toEqual({
        install: `curl -fsSL ${origin}/releases/install.sh | sh`,
        login: `lexebot login --backend ${origin}`,
      });
    }
  });
});
