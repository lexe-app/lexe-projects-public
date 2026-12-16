// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ConnectView,
  CreditsView,
  WalletView,
} from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";
import WalletCard from "./WalletCard.svelte";
import { handBack, walletTab } from "./walletTab";

const sent = vi.hoisted(() => [] as unknown[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
}));
// A code of one dark module, for a QR code to draw.
vi.mock("../lib/client", () => ({
  qrCode: () => ({ size: 1, dark: [true] }),
  endConnect: null,
}));

const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;
/** The clock held where a test reads it: the day before `DEC_4`. */
const NOW = Date.UTC(2026, 11, 3, 12);

function credits(change: Partial<CreditsView> = {}): CreditsView {
  return {
    balance_micro: 0,
    balance: "0 credits",
    spendable: "5,000 credits",
    spendable_from: null,
    out_of_credit: false,
    why_out: null,
    why_out_message: null,
    plan: null,
    wallet: null,
    connect: null,
    can: {
      plan: "start",
      plan_by: ["card"],
      top_up_by: [],
      connect_wallet: true,
    },
    offer: {
      plan_price: "$25",
      allowance: "5,000 credits",
      top_up_min_cents: 1000,
      top_up_min: "$10",
      top_up_default_cents: 2500,
      top_up_default: "$25",
      top_up_max_cents: 100000,
      top_up_max: "$1,000",
      lexe_read_only: false,
      plan_free_months: 0,
      search_price: null,
    },
    payment: null,
    portal: null,
    ...change,
  };
}

const wallet = (standing: WalletView["standing"]): WalletView => ({
  kind: "lexe",
  name: "My Lexe wallet",
  connected_at: DEC_4,
  expires_at: null,
  standing,
});

const flow = (by: ConnectView["by"], state: ConnectView["state"]) =>
  credits({ connect: { by, state } });

describe("the wallet card", () => {
  let open: ReturnType<typeof vi.fn>;
  beforeEach(() => {
    sent.length = 0;
    open = vi.fn(() => ({
      opener: {},
      closed: false,
      close: vi.fn(),
      location: {},
    }));
    vi.spyOn(window, "open").mockImplementation(open as never);
  });
  afterEach(() => {
    walletTab.drop();
    vi.useRealTimers();
  });

  it("offers each way to connect a wallet", () => {
    const { text, lines, click } = render(WalletCard, {
      credits: credits(),
    });
    expect(lines()).toEqual([
      "Connect a Lightning wallet to pay for the plan and top-ups in bitcoin.",
      "A connected wallet lets lexe.bot charge it: for the plan's months " +
        "once you pay for the plan with it, and for the top-ups you ask for. " +
        "You can limit this with a budget in your wallet. Most wallets count " +
        "Lightning fees toward it, so leave a little room.",
    ]);
    expect(text()).toMatch(/^Bitcoin wallet /);
    expect(text()).not.toContain("Paste a connection string");
    click("Lexe");
    click("Alby Go");
    expect(sent).toEqual([
      { kind: "connect_lexe" },
      { kind: "connect_nwc", wallet: "alby_go" },
    ]);
    // Neither approves on a page, which would need a tab.
    expect(open).not.toHaveBeenCalled();
  });

  it("opens a tab on the click for a wallet's page", () => {
    const { click } = render(WalletCard, { credits: credits() });
    click("Coinos");
    click("Alby Hub");
    expect(open.mock.calls).toEqual([
      ["about:blank", "_blank"],
      ["about:blank", "_blank"],
    ]);
    expect(sent).toEqual([
      { kind: "connect_nwc", wallet: "coinos" },
      { kind: "connect_nwc", wallet: "alby" },
    ]);
  });

  it("opens the paste of a wallet that makes a string", () => {
    const { lines, click } = render(WalletCard, { credits: credits() });
    const pasteLines = (name: string, hint: string) => {
      click(name);
      expect(lines()).toContain(hint);
      expect(lines()).toContain(
        "A connection string lets lexe.bot spend from the wallet. It goes " +
          "to lexe.bot and is not kept on this device.",
      );
    };
    pasteLines(
      "Zeus",
      "In Zeus, open Tools → Nostr Wallet Connect service, create a " +
        "connection and copy it.",
    );
    pasteLines(
      "Primal",
      "In Primal, open Settings → Wallet → Connected Apps, create a " +
        "connection and copy it.",
    );
    pasteLines(
      "Other wallet",
      "Create a connection for lexe.bot in your wallet and paste it here.",
    );
    // Picking it again closes it.
    click("Other wallet");
    expect(lines()).not.toContain(
      "Create a connection for lexe.bot in your wallet and paste it here.",
    );
    expect(sent).toEqual([]);
  });

  it("sends a pasted string, and keeps nothing of it", () => {
    const { target, click } = render(WalletCard, { credits: credits() });
    click("Primal");
    const field = target.querySelector<HTMLInputElement>("input")!;
    expect(field.autocomplete).toBe("off");
    expect(target.querySelector("select")).toBeNull();

    const typed = "a made-up string";
    field.value = typed;
    field.dispatchEvent(new Event("input"));
    flushSync();

    // Sent, it leaves the field in the same handler.
    let left: string | null = null;
    target.querySelector("form")!.addEventListener("submit", () => {
      left = field.value;
    });
    field.form!.requestSubmit();
    expect(sent).toEqual([
      { kind: "paste_wallet", uri: typed, wallet: "primal" },
    ]);
    expect(left).toBe("");
  });

  it("hides the string as it's typed", () => {
    const field = (masks: boolean) => {
      vi.stubGlobal("CSS", { supports: () => masks });
      const { target, click } = render(WalletCard, { credits: credits() });
      click("Zeus");
      return target.querySelector<HTMLInputElement>("input")!;
    };
    // Masked, where the browser can, so no password manager offers to keep
    // it; else a password's field.
    const masked = field(true);
    expect(masked.type).toBe("text");
    expect(masked.classList).toContain("secret");
    expect(field(false).type).toBe("password");
    vi.unstubAllGlobals();
  });

  it("shows Lexe's link as a QR code, to scan or open", () => {
    vi.useFakeTimers({ now: DEC_4 * 1000 - 9.6 * 60_000 });
    const link = "https://connect.invalid/lexe/1";
    const open = { kind: "open", link, expires_at: DEC_4 } as const;
    const { target, text, lines, control, click } = render(WalletCard, {
      credits: flow({ kind: "lexe" }, open),
    });
    expect(target.querySelector("svg[role=img]")).not.toBeNull();
    expect(lines()).toEqual([
      "Scan with the Lexe app",
      expect.stringMatching(
        /^QR code expires in 10 minutes \(at \d{1,2}:\d\d [AP]M\)$/,
      ),
      "What you're approving",
    ]);
    const grants = [...target.querySelectorAll("li")];
    expect(grants.map((grant) => grant.textContent?.trim())).toEqual([
      "lexe.bot can charge this wallet for your plan and any top-ups you buy",
      "You won't have to approve each payment",
      "It can't charge more than the budget you set in the wallet",
      "Nothing is charged when you approve",
    ]);
    // It counts down, which a screen reader isn't told each time.
    vi.advanceTimersByTime(60_000);
    flushSync();
    expect(text()).toContain("QR code expires in 9 minutes");
    const hint = target.querySelector(".hint");
    expect(hint?.getAttribute("aria-live")).toBe("off");
    expect(control("Open in Lexe").getAttribute("href")).toBe(link);
    click("Cancel");
    expect(sent).toEqual([{ kind: "dismiss_connect" }]);
  });

  it("opens a wallet's page from its link", () => {
    const link = "https://wallet.invalid/apps/new?flow=1";
    const state = { kind: "open", link, expires_at: DEC_4 } as const;
    const { target, text, control } = render(WalletCard, {
      credits: flow({ kind: "nwc", wallet: "alby" }, state),
    });
    expect(target.querySelector("svg[role=img]")).toBeNull();
    expect(text()).toContain("Approve the connection on Alby Hub's page");
    expect(text()).toContain("This request expires in");
    const page = control("Open Alby Hub");
    expect(page.getAttribute("href")).toBe(link);
    // In a tab of its own, with no hold on this page.
    page.click();
    expect(open).toHaveBeenLastCalledWith("about:blank", "_blank");
    const tab = open.mock.results.at(-1)?.value;
    expect(tab.opener).toBeNull();
    expect(tab.location.href).toBe(link);
  });

  it("neither shows nor opens a web address that isn't plain", () => {
    const link = "https://coin.example@evil.example/x";
    const coinos = { kind: "nwc", wallet: "coinos" } as const;
    const { target, lines, click, set } = render(WalletCard, {
      credits: credits(),
    });
    click("Coinos");
    const tab = open.mock.results[0].value;
    set({ credits: flow(coinos, { kind: "open", link, expires_at: DEC_4 }) });
    expect(lines()).toEqual([
      "This connection's link isn't a plain web address, so this app won't " +
        "open it.",
    ]);
    // No QR code and no link, and the click's tab closes where it was.
    expect(target.querySelector("svg")).toBeNull();
    expect(target.innerHTML).not.toContain("evil.example");
    expect(tab.location.href).toBeUndefined();
    expect(tab.close).toHaveBeenCalled();
    click("Cancel");
    expect(sent.at(-1)).toEqual({ kind: "dismiss_connect" });
  });

  describe("a wallet's page, in the click's tab", () => {
    const link = "https://wallet.invalid/apps/new?flow=1";
    const query = "?flow=1&pubkey=ab&relay=wss%3A%2F%2Frelay.invalid";
    const coinos = { kind: "nwc", wallet: "coinos" } as const;
    const opened = flow(coinos, { kind: "open", link, expires_at: DEC_4 });

    /** Picks Coinos, whose page then opens: its tab, and the card. */
    function openCoinos() {
      const card = render(WalletCard, { credits: credits() });
      card.click("Coinos");
      card.set({ credits: opened });
      const tab = open.mock.results[0].value;
      expect(tab.opener).toBeNull();
      expect(tab.location.href).toBe(link);
      return { ...card, tab };
    }

    it("takes its return page's query, and closes it", async () => {
      const { tab } = openCoinos();
      expect(await handBack(query)).toBe(true);
      expect(sent.at(-1)).toEqual({ kind: "wallet_returned", query });
      expect(tab.close).toHaveBeenCalled();
    });

    it("closes, and stops listening, once the flow ends", async () => {
      const { tab, set } = openCoinos();
      set({ credits: flow(coinos, { kind: "expired" }) });
      expect(tab.close).toHaveBeenCalled();

      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      const back = handBack(query);
      await turns();
      await vi.advanceTimersByTimeAsync(1500);
      expect(await back).toBe(false);
      expect(sent).not.toContainEqual({ kind: "wallet_returned", query });
    });
  });

  it("says a flow is under way", () => {
    const starting = render(WalletCard, {
      credits: flow({ kind: "lexe" }, { kind: "starting" }),
    });
    expect(starting.text()).toContain("Starting…");
    expect(starting.text()).not.toContain("Paste a connection string");
    const completing = render(WalletCard, {
      credits: flow({ kind: "nwc", wallet: null }, { kind: "completing" }),
    });
    expect(completing.text()).toContain("Finishing the connection…");
  });

  it("tries a refused flow again, or closes it", () => {
    const rejected = { kind: "rejected", why: "No budget" } as const;
    const { lines, click } = render(WalletCard, {
      credits: flow({ kind: "nwc", wallet: "zeus" }, rejected),
    });
    expect(lines()).toEqual([
      "The wallet refused the connection.",
      "The wallet said: No budget",
    ]);
    click("Try again");
    click("Close");
    expect(sent).toEqual([
      { kind: "connect_nwc", wallet: "zeus" },
      { kind: "dismiss_connect" },
    ]);
  });

  it("asks for a string again, as none is kept", () => {
    const { target, lines, click, set } = render(WalletCard, {
      credits: credits(),
    });
    click("Zeus");
    const field = target.querySelector<HTMLInputElement>("input")!;
    field.value = "a made-up string";
    field.dispatchEvent(new Event("input"));
    flushSync();
    field.form!.requestSubmit();
    flushSync();

    // The core says it failed: "Try again" shows Zeus's paste, empty.
    const error = { kind: "other", message: "Not a connection string" };
    const failed = { kind: "failed", error } as ConnectView["state"];
    set({ credits: flow({ kind: "pasted" }, failed) });
    expect(lines()).toContain("Not a connection string");
    click("Try again");
    expect(sent.at(-1)).toEqual({ kind: "dismiss_connect" });
    set({ credits: credits() });
    expect(lines()).toContain(
      "In Zeus, open Tools → Nostr Wallet Connect service, create a " +
        "connection and copy it.",
    );
    expect(target.querySelector("input")?.value).toBe("");
  });

  it("only closes a flow another page started", () => {
    const expired = { kind: "expired" } as const;
    const { control, click } = render(WalletCard, {
      credits: flow({ kind: "nwc", wallet: null }, expired),
    });
    expect(() => control("Try again")).toThrow();
    click("Close");
    expect(sent).toEqual([{ kind: "dismiss_connect" }]);
  });

  it("shows the wallet, and disconnects it", () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
    const plan = {
      name: "lexe.bot",
      state: "active",
      paid_until: DEC_4,
      renews_by: "wallet",
      renewal: null,
      method: "wallet",
      allowance: null,
      comeback: null,
    } as const;
    const { text, click } = render(WalletCard, {
      credits: credits({ wallet: wallet({ kind: "ready" }), plan }),
    });
    expect(text()).toMatch(/My Lexe wallet Lexe · Connected \w+ \d+/);
    expect(text()).toContain(
      "The plan then ends on Dec 4 unless you pay another way.",
    );
    expect(text()).toContain(
      "This deletes lexe.bot's copy of the connection. Revoke it in your " +
        "wallet too.",
    );
    expect(text()).not.toContain("Connect again");
    click("Disconnect");
    expect(sent).toEqual([{ kind: "disconnect_wallet" }]);
  });

  it("offers Lexe, saying it connects read only, where it does", () => {
    const offer = { ...credits().offer, lexe_read_only: true };
    const { lines, click } = render(WalletCard, {
      credits: credits({ offer }),
    });
    expect(lines()).toContain(
      "A connected wallet lets lexe.bot charge it: for the plan's months " +
        "once you pay for the plan with it, and for the top-ups you ask for. " +
        "You can limit this with a budget in your wallet. Most wallets count " +
        "Lightning fees toward it, so leave a little room. A Lexe " +
        "wallet connects read only here, so staging can't charge it.",
    );
    click("Lexe");
    expect(sent).toEqual([{ kind: "connect_lexe" }]);
  });

  it("shows a Lexe wallet read alone, without connecting again", () => {
    const { text } = render(WalletCard, {
      credits: credits({ wallet: wallet({ kind: "read_only" }) }),
    });
    expect(text()).toContain("Read only: staging can't charge a Lexe wallet.");
    expect(text()).not.toContain("Connect again");
  });

  it("offers to connect a revoked wallet again", () => {
    const revoked = wallet({ kind: "revoked", why: "Revoked" });
    const { text, click } = render(WalletCard, {
      credits: credits({ wallet: revoked }),
    });
    expect(text()).toContain("This connection was revoked");
    // Under "Connect again", the ways, without the lead.
    expect(text()).toContain("Connect again Lexe Coinos");
    expect(text()).not.toContain("Connect a Lightning wallet");
    click("Lexe");
    expect(sent).toEqual([{ kind: "connect_lexe" }]);
  });
});
