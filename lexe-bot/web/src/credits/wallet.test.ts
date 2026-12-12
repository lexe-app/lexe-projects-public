import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  ConnectView,
  CreditsView,
  PlanView,
  WalletView,
} from "../../wasm/lexe_bot_wasm.js";
import {
  connectHint,
  disconnectNote,
  flowPanel,
  NWC_WALLETS,
  offersConnect,
  showsWallet,
  walletLines,
  walletSummary,
} from "./wallet";

const now = Date.UTC(2026, 10, 14, 12);
/** Nov 2, Dec 4 and Nov 15, noon UTC, in unix seconds. */
const NOV_2 = Date.UTC(2026, 10, 2, 12) / 1000;
const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;
const NOV_15 = Date.UTC(2026, 10, 15, 12) / 1000;
/** A time of day, as the user's zone says it. */
const TIME = /\d{1,2}:\d\d [AP]M/.source;

function wallet(change: Partial<WalletView> = {}): WalletView {
  return {
    kind: "lexe",
    name: "Lexe",
    connected_at: NOV_2,
    expires_at: null,
    standing: { kind: "ready" },
    ...change,
  };
}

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

function open(by: ConnectView["by"], link: string): ConnectView {
  return { by, state: { kind: "open", link, expires_at: NOV_15 } };
}

const APP_LINK = "nostr+walletauth://wallet.invalid?secret=1";
const PAGE_LINK = "https://wallet.invalid/apps/new?flow=1";

describe("the wallet card", () => {
  it("shows while wallets are on here, or one is connected", () => {
    expect(showsWallet(credits())).toBe(true);
    const off = { ...credits().can, connect_wallet: false };
    expect(showsWallet(credits({ can: off }))).toBe(false);
    expect(showsWallet(credits({ can: off, wallet: wallet() }))).toBe(true);
  });

  it("offers to connect one, or again, once it can't be charged", () => {
    expect(offersConnect(credits())).toBe(true);
    expect(offersConnect(credits({ wallet: wallet() }))).toBe(false);
    const retrying = { kind: "retrying", why: "", at: NOV_15 } as const;
    expect(
      offersConnect(credits({ wallet: wallet({ standing: retrying }) })),
    ).toBe(false);
    for (const standing of [
      { kind: "revoked", why: "" },
      { kind: "expired" },
    ] as const) {
      expect(offersConnect(credits({ wallet: wallet({ standing }) }))).toBe(
        true,
      );
    }
    const readOnly = { kind: "read_only" } as const;
    expect(
      offersConnect(credits({ wallet: wallet({ standing: readOnly }) })),
    ).toBe(false);
    const off = { ...credits().can, connect_wallet: false };
    expect(offersConnect(credits({ can: off }))).toBe(false);
  });

  it("runs the NWC wallets as lexe-router's picker, in its order", () => {
    expect(NWC_WALLETS.map((w) => [w.name, w.flow])).toEqual([
      ["Coinos", "page"],
      ["Alby Hub", "page"],
      ["Alby Go", "app"],
      ["Zeus", "paste"],
      ["Primal", "paste"],
      ["Other wallet", "paste"],
    ]);
    const hints = NWC_WALLETS.map((w) => w.flow === "paste" && w.hint);
    expect(hints.filter(Boolean)).toEqual([
      "In Zeus, open Tools → Nostr Wallet Connect service, create a " +
        "connection and copy it.",
      "In Primal, open Settings → Wallet → Connected Apps, create a " +
        "connection and copy it.",
      "Create a connection for lexe.bot in your wallet and paste it here.",
    ]);
  });
});

describe("a flow that connects a wallet", () => {
  it("says it's under way", () => {
    const by = { kind: "lexe" } as const;
    expect(flowPanel({ by, state: { kind: "starting" } })).toEqual({
      kind: "busy",
      line: "Starting…",
    });
    expect(flowPanel({ by, state: { kind: "completing" } })).toEqual({
      kind: "busy",
      line: "Finishing the connection…",
    });
    expect(flowPanel({ by, state: { kind: "connected" } })).toBeNull();
  });

  it("shows Lexe's link to scan or open in the app", () => {
    const link = "https://connect.invalid/lexe/1";
    const panel = flowPanel(open({ kind: "lexe" }, link));
    expect(panel).toMatchObject({
      kind: "open",
      link,
      open: "Open in Lexe",
      page: false,
    });
    const [scan, waiting] = panel?.kind === "open" ? panel.lines : [];
    expect(scan).toBe(
      "Scan this with the Lexe app, or open it on this device, and approve " +
        "the connection there.",
    );
    expect(waiting).toMatch(
      new RegExp(`^Waiting for your approval until ${TIME}\\.$`),
    );
  });

  it("names the wallet whose app approves it", () => {
    const by = { kind: "nwc", wallet: "alby_go" } as const;
    const panel = flowPanel(open(by, APP_LINK));
    expect(panel).toMatchObject({ open: "Open in wallet", page: false });
    expect(panel?.kind === "open" && panel.lines[0]).toBe(
      "Scan this with Alby Go, or open it on this device, and approve the " +
        "connection there.",
    );
    for (const wallet of ["other", null] as const) {
      const other = flowPanel(open({ kind: "nwc", wallet }, APP_LINK));
      expect(other?.kind === "open" && other.lines[0]).toMatch(
        /^Scan this with your wallet, /,
      );
    }
  });

  it("opens the page of a wallet that approves on it", () => {
    const by = { kind: "nwc", wallet: "coinos" } as const;
    const panel = flowPanel(open(by, PAGE_LINK));
    expect(panel).toMatchObject({
      kind: "open",
      link: PAGE_LINK,
      open: "Open Coinos",
      page: true,
    });
    const [approve, waiting] = panel?.kind === "open" ? panel.lines : [];
    expect(approve).toBe("Approve the connection on Coinos's page.");
    expect(waiting).toMatch(/^Waiting for your approval until /);
    const unnamed = flowPanel(open({ kind: "nwc", wallet: null }, PAGE_LINK));
    expect(unnamed).toMatchObject({
      lines: ["Approve the connection on your wallet's page.", waiting],
      open: "Open your wallet",
    });
  });

  it("withholds a web address that isn't plain, for any wallet", () => {
    const link = "https://coin.example@evil.example/x";
    const line =
      "This connection's link isn't a plain web address, so this app " +
      "won't open it.";
    const coinos = { kind: "nwc", wallet: "coinos" } as const;
    for (const by of [{ kind: "lexe" } as const, coinos]) {
      expect(flowPanel(open(by, link))).toEqual({ kind: "withheld", line });
    }
  });

  it("says why it ended, and tries the same flow again", () => {
    const by = { kind: "nwc", wallet: "zeus" } as const;
    const again = { kind: "connect_nwc", wallet: "zeus" };
    const rejected = { kind: "rejected", why: "Budget too high" } as const;
    expect(flowPanel({ by, state: rejected })).toEqual({
      kind: "ended",
      lines: [
        "The wallet refused the connection.",
        "The wallet said: Budget too high",
      ],
      again,
    });
    const silent = { kind: "rejected", why: null } as const;
    expect(flowPanel({ by, state: silent })).toMatchObject({
      lines: ["The wallet refused the connection."],
    });
    expect(
      flowPanel({ by: { kind: "lexe" }, state: { kind: "expired" } }),
    ).toEqual({
      kind: "ended",
      lines: ["The request ran out before it was approved."],
      again: { kind: "connect_lexe" },
    });
    const error = { kind: "other", message: "That isn't a connection string" };
    const failed = { kind: "failed", error } as ConnectView["state"];
    // A string isn't kept: its paste shows again.
    expect(flowPanel({ by: { kind: "pasted" }, state: failed })).toEqual({
      kind: "ended",
      lines: ["That isn't a connection string"],
      again: "paste",
    });
    // Another page's flow, whose wallet this one doesn't know, just closes.
    const unknown = { kind: "nwc", wallet: null } as const;
    expect(flowPanel({ by: unknown, state: failed })).toMatchObject({
      again: null,
    });
  });
});

describe("the connected wallet", () => {
  it("says its kind, unless its name does, and when it connected", () => {
    expect(walletSummary(wallet(), now)).toBe("Connected Nov 2");
    const mine = wallet({ name: "My lexe" });
    expect(walletSummary(mine, now)).toBe("Lexe · Connected Nov 2");
    expect(walletSummary(wallet({ name: "LEXE" }), now)).toBe(
      "Connected Nov 2",
    );
    const nwc = wallet({ kind: "nwc", name: "Alby Hub" });
    expect(walletSummary(nwc, now)).toBe(
      "Nostr Wallet Connect · Connected Nov 2",
    );
    expect(walletSummary(wallet({ kind: "other" }), now)).toBe(
      "Connected Nov 2",
    );
  });

  it("says nothing more while it can be charged", () => {
    expect(walletLines(wallet(), now)).toEqual([]);
    const unknown = wallet({ standing: { kind: "unknown" } });
    expect(walletLines(unknown, now)).toEqual([]);
  });

  it("says when its connection ends", () => {
    const ends = wallet({ expires_at: DEC_4 });
    expect(walletLines(ends, now)).toEqual(["Its connection ends Dec 4."]);
  });

  it("says a charge for the plan failed, and when it's tried again", () => {
    const why = "The wallet has too little to pay $25";
    const retrying = wallet({
      standing: { kind: "retrying", why, at: NOV_15 },
    });
    const [line, said] = walletLines(retrying, now);
    expect(line).toMatch(
      new RegExp(
        `^Couldn't charge it for the plan\\. Trying again Nov 15, ${TIME}\\.$`,
      ),
    );
    expect(said).toBe(`The wallet said: ${why}`);
  });

  describe("in a language that puts the time first", () => {
    afterEach(() => vi.unstubAllGlobals());

    it("says when it's tried again, time first", () => {
      vi.stubGlobal("navigator", { language: "vi" });
      const at = new Date(2026, 10, 15, 9, 30).getTime() / 1000;
      const retrying = wallet({ standing: { kind: "retrying", why: "", at } });
      expect(walletLines(retrying, now)).toEqual([
        "Couldn't charge it for the plan. Trying again 9:30 15 thg 11.",
      ]);
    });
  });

  it("says a revoked connection needs connecting again", () => {
    const why = "The connection was revoked in the wallet";
    const revoked = wallet({ standing: { kind: "revoked", why } });
    expect(walletLines(revoked, now)).toEqual([
      "This connection was revoked, so lexe.bot can't charge it. Connect the " +
        "wallet again to pay with it.",
      `The wallet said: ${why}`,
    ]);
    const silent = wallet({ standing: { kind: "revoked", why: "" } });
    expect(walletLines(silent, now)).toHaveLength(1);
  });

  it("says a Lexe wallet read alone can't be charged", () => {
    const readOnly = wallet({ standing: { kind: "read_only" } });
    expect(walletLines(readOnly, now)).toEqual([
      "Read only: staging can't charge a Lexe wallet.",
    ]);
  });

  it("says what a connection lets lexe.bot do, as the offer says", () => {
    const lead =
      "A connected wallet lets lexe.bot charge it: for the plan's months " +
      "once you pay for the plan with it, and for the top-ups you ask for. ";
    const nwc = "; an NWC wallet charges up to the budget you set in it.";
    expect(connectHint(credits())).toBe(
      `${lead}A Lexe wallet can't limit a connection yet${nwc}`,
    );
    const offer = { ...credits().offer, lexe_read_only: true };
    expect(connectHint(credits({ offer }))).toBe(
      `${lead}A Lexe wallet connects read only here, so staging can't ` +
        `charge it${nwc}`,
    );
  });

  it("says an expired connection needs connecting again", () => {
    const standing = { kind: "expired" } as const;
    expect(walletLines(wallet({ standing, expires_at: NOV_2 }), now)).toEqual([
      "This connection ended on Nov 2. Connect the wallet again to pay with it.",
    ]);
    expect(walletLines(wallet({ standing }), now)).toEqual([
      "This connection has ended. Connect the wallet again to pay with it.",
    ]);
  });

  it("says disconnecting ends the plan it renews", () => {
    const plan = (renews_by: PlanView["renews_by"]): PlanView => ({
      name: "lexe.bot",
      state: "active",
      paid_until: DEC_4,
      renews_by,
      renewal: null,
      method: "wallet",
      allowance: null,
      comeback: null,
    });
    expect(disconnectNote(credits({ plan: plan("wallet") }), now)).toBe(
      "The plan then ends on Dec 4 unless you pay another way.",
    );
    // Its months ended, as its renewal is tried again.
    const ended = { ...plan("wallet"), paid_until: NOV_2 };
    expect(disconnectNote(credits({ plan: ended }), now)).toBe(
      "The plan then ends at once unless you pay another way.",
    );
    expect(disconnectNote(credits({ plan: plan("card") }), now)).toBeNull();
    expect(disconnectNote(credits(), now)).toBeNull();
  });
});
