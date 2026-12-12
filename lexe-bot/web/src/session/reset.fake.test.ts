// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { startApp } from "../test/app";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

describe("an account reset elsewhere, on the fake", () => {
  beforeEach(() => vi.resetModules());

  it("signs out to the sign-in page, with the core's notice", {
    timeout: 30_000,
  }, async () => {
    const { shows } = await startApp("reset_elsewhere", "/settings");
    await shows("Account number");
    await shows("This account was reset on");
    expect(location.pathname).toBe("/sign-in");
    await shows("Email or account number");
  });
});
