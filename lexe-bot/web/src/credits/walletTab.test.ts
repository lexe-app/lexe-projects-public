// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { turns } from "../test/turns";
import { handBack, WalletTab } from "./walletTab";

const sent = vi.hoisted(() => [] as unknown[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
}));

/** A tab as a browser opens one, which records where it goes. */
function fakeTab() {
  return {
    opener: {} as unknown,
    closed: false,
    location: { href: "about:blank" },
    close() {
      this.closed = true;
    },
  };
}

const PAGE = "https://wallet.invalid/apps/new?flow=1";
const QUERY = "?flow=1&pubkey=ab&relay=wss%3A%2F%2Frelay.invalid";

/** The return page's message, posted `ago` milliseconds ago. */
const returned = (query: string, ago = 0) => ({
  kind: "returned",
  query,
  at: Date.now() - ago,
});

const channels: BroadcastChannel[] = [];

/** Another page of this origin on the return's channel: what it heard. */
function otherPage() {
  const channel = new BroadcastChannel("lexe-bot:wallet-return");
  channels.push(channel);
  const heard: unknown[] = [];
  channel.onmessage = ({ data }) => heard.push(data);
  return { heard, post: (data: unknown) => channel.postMessage(data) };
}

let tab: ReturnType<typeof fakeTab>;
let wallet: WalletTab;
beforeEach(() => {
  sent.length = 0;
  tab = fakeTab();
  wallet = new WalletTab(() => tab as unknown as Window);
});
afterEach(() => {
  wallet.drop();
  for (const channel of channels.splice(0)) channel.close();
  vi.useRealTimers();
});

describe("WalletTab", () => {
  it("opens a disowned blank tab on the click, then the wallet's page", () => {
    const open = vi.fn(() => tab as unknown as Window);
    wallet = new WalletTab(open);
    wallet.start();
    expect(open).toHaveBeenCalledWith("about:blank");
    expect(tab.opener).toBeNull();
    expect(wallet.go(PAGE)).toBe(true);
    expect(tab.location.href).toBe(PAGE);
    // Each view of the open flow asks again; the page loads once.
    tab.location.href = "https://wallet.invalid/approving";
    expect(wallet.go(PAGE)).toBe(false);
    expect(tab.location.href).toBe("https://wallet.invalid/approving");
  });

  it("opens the page on a click of its link, disowned", () => {
    expect(wallet.openPage(PAGE)).toBe(true);
    expect(tab.opener).toBeNull();
    expect(tab.location.href).toBe(PAGE);
    expect(new WalletTab(() => null).openPage(PAGE)).toBe(false);
  });

  it("sends a posted query once, answers, and closes its tab", async () => {
    wallet.start();
    const page = otherPage();
    page.post(returned(QUERY));
    page.post(returned(QUERY));
    await turns();
    expect(sent).toEqual([{ kind: "wallet_returned", query: QUERY }]);
    expect(page.heard).toEqual([{ kind: "taken", query: QUERY }]);
    expect(tab.closed).toBe(true);
  });

  it("ignores what isn't a fresh query", async () => {
    wallet.start();
    const page = otherPage();
    page.post(QUERY);
    page.post(null);
    page.post({ ...returned(QUERY), kind: "taken" });
    page.post({ kind: "returned", query: QUERY });
    page.post({ kind: "returned", query: 1, at: Date.now() });
    // Older than its return page waits for an answer.
    page.post(returned(QUERY, 1001));
    page.post(returned("?flow=last"));
    await turns();
    expect(sent).toEqual([{ kind: "wallet_returned", query: "?flow=last" }]);
  });

  it("stops listening once the flow ends", async () => {
    wallet.start();
    wallet.drop();
    expect(tab.closed).toBe(true);
    const page = otherPage();
    page.post(returned(QUERY));
    await turns();
    expect(sent).toEqual([]);
    expect(page.heard).toEqual([]);
  });
});

describe("handBack", () => {
  it("hands the query to the tab whose flow opened the page", async () => {
    wallet.start();
    expect(await handBack(QUERY)).toBe(true);
    expect(sent).toEqual([{ kind: "wallet_returned", query: QUERY }]);
    expect(tab.closed).toBe(true);
  });

  it("takes only the answer to its own query", async () => {
    const page = otherPage();
    let taken: boolean | undefined;
    handBack(QUERY).then((t) => {
      taken = t;
    });
    await turns();
    const at = expect.any(Number);
    expect(page.heard).toEqual([{ kind: "returned", query: QUERY, at }]);
    page.post({ kind: "taken", query: "?flow=other" });
    page.post(returned(QUERY));
    await turns();
    expect(taken).toBeUndefined();
    page.post({ kind: "taken", query: QUERY });
    await turns();
    expect(taken).toBe(true);
  });

  it("goes on alone when no tab answers in time", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    let taken: boolean | undefined;
    handBack(QUERY).then((t) => {
      taken = t;
    });
    await turns();
    await vi.advanceTimersByTimeAsync(1499);
    expect(taken).toBeUndefined();
    await vi.advanceTimersByTimeAsync(1);
    expect(taken).toBe(false);
  });
});
