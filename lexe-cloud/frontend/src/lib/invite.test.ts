import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { dropInvite, inviteLink, keptInvite, takeInviteLink } from "./invite";

/** A tab's address, history and session storage, as the app uses them. */
function stubTab() {
  const address = new URL("https://lexe.cloud/");
  const storage = new Map<string, string>();
  const go = (_: unknown, __: string, url: string) => {
    address.href = new URL(url, address).href;
  };
  vi.stubGlobal("location", address);
  vi.stubGlobal("history", { pushState: go, replaceState: go });
  vi.stubGlobal("sessionStorage", {
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, value: string) => storage.set(key, value),
    removeItem: (key: string) => storage.delete(key),
  });
  return {
    /** Where the tab is, as its address bar shows it. */
    at: () => address.pathname + address.search + address.hash,
    /** Loads `url` in the tab, which keeps its session storage. */
    load(url: string) {
      address.href = new URL(url, address).href;
    },
  };
}

describe("an invite link", () => {
  let tab: ReturnType<typeof stubTab>;
  beforeEach(() => {
    tab = stubTab();
  });
  afterEach(() => vi.unstubAllGlobals());

  it("leaves the address bar, and the tab keeps its code", () => {
    const code = "q2Kd8_Xz-0aB1cD2eF3gH4";
    tab.load(inviteLink("https://lexe.cloud", code));
    expect(tab.at()).toBe(`/app#invite=${code}`);
    takeInviteLink();
    expect(tab.at()).toBe("/app");
    expect(keptInvite()).toBe(code);

    // Through a reload, as the steps of saving a root secret may take.
    tab.load("/app");
    takeInviteLink();
    expect(keptInvite()).toBe(code);

    dropInvite();
    expect(keptInvite()).toBeNull();
  });

  it("keeps the query, and an empty one keeps nothing", () => {
    tab.load("/app?checkout=done#invite=");
    takeInviteLink();
    expect(tab.at()).toBe("/app?checkout=done");
    expect(keptInvite()).toBeNull();
  });

  it("is not any other fragment", () => {
    tab.load("/code#k7mq3x");
    takeInviteLink();
    expect(tab.at()).toBe("/code#k7mq3x");
    expect(keptInvite()).toBeNull();
  });
});
