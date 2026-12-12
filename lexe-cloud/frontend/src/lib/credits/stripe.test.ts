import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { router } from "../router.svelte";
import {
  forgetStripeReturn,
  keepStripeTopup,
  resumeStripeTopup,
  takeStripeReturn,
} from "./stripe";

/** A tab's address, history and session storage, as the app uses them. */
function stubTab() {
  const address = new URL("https://lexe.cloud/");
  const storage = new Map<string, string>();
  const go = (_: unknown, __: string, url: string) => {
    address.href = new URL(url, address).href;
  };
  vi.stubGlobal("location", address);
  vi.stubGlobal("history", { pushState: go, replaceState: go });
  vi.stubGlobal("window", { scrollTo: () => {} });
  vi.stubGlobal("sessionStorage", {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
    removeItem: (key: string) => storage.delete(key),
  });
  return {
    /** Where the tab is, as its address bar shows it. */
    at: () => address.pathname + address.search,
    /** Loads `url` in the tab, which keeps its session storage. */
    load(url: string) {
      address.href = new URL(url, address).href;
      router.path = address.pathname;
    },
    storage,
  };
}

describe("a Stripe top-up", () => {
  let tab: ReturnType<typeof stubTab>;
  beforeEach(() => {
    tab = stubTab();
  });
  afterEach(() => vi.unstubAllGlobals());

  it("leaves nothing behind back from Stripe, though no card resumes it", () => {
    tab.load("/app/desktop");
    keepStripeTopup(7);
    tab.load("/app?checkout=done");
    takeStripeReturn();

    // As when the credit lands first: the desktop page wakes the desktop
    // and never shows its card.
    expect(tab.at()).toBe("/app/desktop");
    expect(router.path).toBe("/app/desktop");
    expect(tab.storage.size).toBe(0);

    // The card the page shows, if a wake needs credit, resumes it, once.
    expect(resumeStripeTopup()).toBe(7);
    expect(resumeStripeTopup()).toBeNull();
  });

  it("is resumed only by the card on the page it was started on", () => {
    tab.load("/app");
    keepStripeTopup(8);
    tab.load("/app?checkout=done");
    takeStripeReturn();
    expect(tab.at()).toBe("/app");

    router.path = "/app/desktop";
    expect(resumeStripeTopup()).toBeNull();
    router.path = "/app";
    expect(resumeStripeTopup()).toBe(8);
  });

  it("is forgotten once its page no longer needs credit", () => {
    tab.load("/app/desktop");
    keepStripeTopup(11);
    tab.load("/app?checkout=done");
    takeStripeReturn();

    // The desktop woke without the card; hours later its credit runs out,
    // a wake is refused, and the page shows the card.
    forgetStripeReturn();
    expect(resumeStripeTopup()).toBeNull();
  });

  it("is dropped if cancelled, or lost", () => {
    tab.load("/app/desktop");
    keepStripeTopup(9);
    tab.load("/app?checkout=cancelled");
    takeStripeReturn();
    expect(tab.at()).toBe("/app/desktop");
    expect(tab.storage.size).toBe(0);
    expect(resumeStripeTopup()).toBeNull();

    // Another tab's return keeps no top-up here.
    tab.load("/app?checkout=done");
    takeStripeReturn();
    expect(tab.at()).toBe("/app");
    expect(resumeStripeTopup()).toBeNull();
  });

  it("stays kept until Stripe's page returns to the app", () => {
    tab.load("/app/desktop");
    keepStripeTopup(10);
    // Back from Stripe's page with the browser's Back button, say.
    tab.load("/app/desktop");
    takeStripeReturn();
    expect(tab.storage.size).toBe(1);
    expect(resumeStripeTopup()).toBeNull();
  });
});
