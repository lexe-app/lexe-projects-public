// @vitest-environment happy-dom
import type { Component } from "svelte";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { WalletTab } from "../credits/walletTab";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";
import SignedOut from "./SignedOut.svelte";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

const QUERY = "?flow=fake-1&pubkey=ab&relay=wss%3A%2F%2Frelay.invalid";
const RETURN = `/connect/nwc/return${QUERY}`;

// The app at the return page, where a wallet sends its tab back.
let App: Component;
let Tab: typeof WalletTab;
let navigate: (path: string, options: { replace: boolean }) => void;
beforeAll(async () => {
  history.replaceState(null, "", RETURN);
  App = (await import("../App.svelte")).default;
  Tab = (await import("../credits/walletTab")).WalletTab;
  navigate = (await import("../lib/router.svelte")).navigate;
});
afterEach(() => {
  navigate(RETURN, { replace: true });
  makeClient.mockClear();
  vi.useRealTimers();
});

describe("back from a wallet's page", () => {
  it("hands the query to the tab whose flow opened the page", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const close = vi.spyOn(window, "close").mockImplementation(() => {});
    const tab = { opener: null, closed: false, close() {}, location: {} };
    const wallet = new Tab(() => tab as unknown as Window);
    wallet.start();

    const { lines } = render(App, {});
    await turns();
    expect(close).toHaveBeenCalled();
    expect(lines()).toContain(
      "Your wallet is connecting in your other lexe.bot tab, so you can " +
        "close this tab.",
    );
    // It never loads, so never sends the query too.
    await vi.advanceTimersByTimeAsync(2000);
    expect(makeClient).not.toHaveBeenCalled();
    wallet.drop();
  });

  it("loads on its own when no tab takes the query", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { lines } = render(App, {});
    // It says what it's doing from the first frame, as it waits, then loads.
    expect(lines()).toEqual(["Connecting your wallet"]);
    await turns();
    await vi.advanceTimersByTimeAsync(1499);
    expect(makeClient).not.toHaveBeenCalled();
    expect(lines()).toEqual(["Connecting your wallet"]);
    await vi.advanceTimersByTimeAsync(1);
    expect(makeClient).toHaveBeenCalledOnce();
    expect(lines()).toEqual(["Connecting your wallet"]);
  });

  it("loads anywhere else as before", () => {
    navigate("/", { replace: true });
    const { lines } = render(App, {});
    expect(lines()).toEqual(["Loading"]);
    expect(makeClient).toHaveBeenCalledOnce();
  });

  it("asks to sign in to finish connecting", () => {
    const { lines } = render(SignedOut, {
      page: "sign_in",
      notice: "Sign in to finish connecting your wallet.",
      error: null,
      unfinished: false,
      working: null,
    });
    expect(lines()).toContain("Sign in to finish connecting your wallet.");
  });
});
