// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { STAGING_BUILDS } from "../lib/apps";
import type { ClientKind } from "../lib/client";
import { startApp } from "../test/app";

const kind = vi.hoisted(() => ({ value: "prod" as ClientKind }));
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
  get clientKind() {
    return kind.value;
  },
}));

beforeEach(() => {
  vi.resetModules();
});

const OFFER = "lexe.bot is also an app for a Mac with Apple silicon.";
const STAGING = `${OFFER} Download it from lexe.bot staging on GitHub.`;

/**
 * The app on the fake, as `client`'s, in `scenario` at `path`, once it
 * shows `words`.
 */
async function open(
  client: ClientKind,
  scenario: FakeScenario,
  path: string,
  words: string,
) {
  kind.value = client;
  const app = await startApp(scenario, path);
  await app.shows(words);
  /** The offer's link, if the page shows one. */
  const link = () =>
    [...app.target.querySelectorAll<HTMLAnchorElement>("a")].find((a) =>
      a.closest("p")?.textContent?.includes(OFFER),
    );
  return { ...app, link };
}

describe("the Mac app's offer", () => {
  it("links prod's Settings to its own download", async () => {
    const { text, link } = await open(
      "prod",
      "signed_in",
      "/settings/device",
      "Sign out removes the account",
    );
    expect(text()).toContain(`${OFFER} Download the app`);
    expect(link()?.getAttribute("href")).toBe(
      `${location.origin}/releases/app/macos/lexe.bot.zip`,
    );
    expect(link()?.hasAttribute("download")).toBe(true);
    expect(link()?.hasAttribute("target")).toBe(false);
    expect(link()?.hasAttribute("rel")).toBe(false);
  });

  it("links staging's Settings to its builds on GitHub", async () => {
    const { text, link } = await open(
      "staging",
      "signed_in",
      "/settings/device",
      "Sign out removes the account",
    );
    expect(text()).toContain(STAGING);
    expect(link()?.getAttribute("href")).toBe(STAGING_BUILDS);
    expect(link()?.getAttribute("target")).toBe("_blank");
    expect(link()?.getAttribute("rel")).toBe("noopener");
  });

  for (const client of ["fake", "dev"] as const) {
    for (const [scenario, path, words] of [
      ["signed_in", "/settings/device", "Sign out removes the account"],
      ["signed_out", "/sign-in", "Forgot your password?"],
    ] as const) {
      it(`leaves ${path} without it on the ${client} client`, async () => {
        const { text } = await open(client, scenario, path, words);
        expect(text()).not.toContain(OFFER);
      });
    }
  }

  for (const [page, scenario, path, words] of [
    ["sign-in", "signed_out", "/sign-in", "Forgot your password?"],
    ["sign-up", "signed_out", "/sign-up", "Have an account?"],
    ["invite's choice", "invite_required", "/sign-up", "I have an invite code"],
  ] as const) {
    it(`links prod's ${page} to its own download`, async () => {
      const { link } = await open("prod", scenario, path, words);
      expect(link()?.getAttribute("href")).toBe(
        `${location.origin}/releases/app/macos/lexe.bot.zip`,
      );
      expect(link()?.closest(".app-invite")).not.toBeNull();
    });
  }

  it("leaves prod's recovery without it", async () => {
    const { text } = await open("prod", "signed_out", "/recover", "Recover");
    expect(text()).not.toContain(OFFER);
  });

  it("leaves staging's sign-in without it", async () => {
    const { text } = await open(
      "staging",
      "signed_out",
      "/sign-in",
      "Forgot your password?",
    );
    expect(text()).not.toContain(OFFER);
  });
});
