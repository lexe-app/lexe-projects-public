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
  expiryLine,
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
    id: 1,
    kind: "lexe",
    name: "Lexe",
    connected_at: NOV_2,
    expires_at: null,
    standing: { kind: "ready" },
    pays: true,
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
    methods: { card: null, wallets: [], plan: null, top_up: null },
    connect: null,
    can: {
      plan: "start",
      plan_by: ["card"],
      top_up_by: [],
      connect_wallet: true,
      add_card: false,
      invoice: false,
    },
    offer: {
      plan_price: "$25",
      allowance: "5,000 credits",
      weekly: "5,000 subscription credits",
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
    changing: null,
    ...change,
  };
}

function open(by: ConnectView["by"], link: string): ConnectView {
  const state = { kind: "open", link, expires_at: NOV_15 } as const;
  return { by, state, replaces: null, wallet: null };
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
  const NWC_CHARGES = [
    "lexe.bot can charge this wallet for your plan and any top-ups you buy",
    "You won't have to approve each payment",
    "Nothing is charged when you approve",
  ];
  const panelOf = ({ by, state }: Pick<ConnectView, "by" | "state">) =>
    flowPanel({ by, state, replaces: null, wallet: null }, credits().offer);

  it("says it's under way", () => {
    const by = { kind: "lexe" } as const;
    expect(panelOf({ by, state: { kind: "starting" } })).toEqual({
      kind: "busy",
      line: "Starting…",
    });
    expect(panelOf({ by, state: { kind: "completing" } })).toEqual({
      kind: "busy",
      line: "Finishing the connection…",
    });
    expect(panelOf({ by, state: { kind: "connected" } })).toBeNull();
  });

  it("shows Lexe's link to scan or open in the app", () => {
    const link = "https://connect.invalid/lexe/1";
    expect(panelOf(open({ kind: "lexe" }, link))).toEqual({
      kind: "open",
      link,
      ask: "Scan with the Lexe app",
      grants: [
        "lexe.bot can charge your Lexe wallet for your plan and any top-ups " +
          "you buy",
        "You won't have to approve each payment",
        "It can't charge more than the monthly budget you approve, fees " +
          "included",
        "Nothing is charged when you approve",
      ],
      expires_at: NOV_15 * 1000,
      open: "Open in Lexe",
      page: false,
    });
  });

  it("says a Lexe wallet connects read only, where the offer does", () => {
    const readOnly = { ...credits().offer, lexe_read_only: true };
    const grants = (by: ConnectView["by"]) =>
      flowPanel(open(by, APP_LINK), readOnly);
    expect(grants({ kind: "lexe" })).toMatchObject({
      grants: [
        "lexe.bot can see your Lexe wallet and its balance",
        "It can't charge the wallet, as this is staging",
      ],
    });
    expect(grants({ kind: "nwc", wallet: "alby_go" })).toMatchObject({
      grants: NWC_CHARGES,
    });
  });

  it("names the wallet whose app approves it", () => {
    const by = { kind: "nwc", wallet: "alby_go" } as const;
    expect(panelOf(open(by, APP_LINK))).toMatchObject({
      ask: "Scan with Alby Go",
      open: "Open in wallet",
      page: false,
    });
    for (const wallet of ["other", null] as const) {
      expect(panelOf(open({ kind: "nwc", wallet }, APP_LINK))).toMatchObject({
        ask: "Scan with your wallet",
      });
    }
  });

  it("opens the page of a wallet that approves on it", () => {
    const by = { kind: "nwc", wallet: "coinos" } as const;
    expect(panelOf(open(by, PAGE_LINK))).toMatchObject({
      kind: "open",
      link: PAGE_LINK,
      ask: "Approve the connection on Coinos's page",
      grants: NWC_CHARGES,
      open: "Open Coinos",
      page: true,
    });
    const unnamed = open({ kind: "nwc", wallet: null }, PAGE_LINK);
    expect(panelOf(unnamed)).toMatchObject({
      ask: "Approve the connection on your wallet's page",
      open: "Open your wallet",
    });
  });

  it("says when it expires: how long is left, and the time", () => {
    const panel = (page: boolean) => ({
      kind: "open" as const,
      link: "",
      ask: "",
      grants: [],
      expires_at: now,
      open: "",
      page,
    });
    const at = (left: number, page = false) =>
      expiryLine(panel(page), now - left);
    const says = (words: string) =>
      expect.stringMatching(new RegExp(`^${words} \\(at ${TIME}\\)$`));
    expect(at(600_000)).toEqual(says("QR code expires in 10 minutes"));
    expect(at(540_000)).toEqual(says("QR code expires in 9 minutes"));
    expect(at(60_000)).toEqual(says("QR code expires in 1 minute"));
    expect(at(59_999)).toEqual(says("QR code expires in less than a minute"));
    // The server says when it has ended, which may be a little later.
    expect(at(-5_000)).toEqual(says("QR code expires in less than a minute"));
    expect(at(540_000, true)).toEqual(
      says("This request expires in 9 minutes"),
    );
  });

  it("withholds a web address that isn't plain, for any wallet", () => {
    const link = "https://coin.example@evil.example/x";
    const line =
      "This connection's link isn't a plain web address, so this app " +
      "won't open it.";
    const coinos = { kind: "nwc", wallet: "coinos" } as const;
    for (const by of [{ kind: "lexe" } as const, coinos]) {
      expect(panelOf(open(by, link))).toEqual({ kind: "withheld", line });
    }
  });

  it("says why it ended, and tries the same flow again", () => {
    const by = { kind: "nwc", wallet: "zeus" } as const;
    const again = { kind: "connect_nwc", wallet: "zeus" };
    const rejected = { kind: "rejected", why: "Budget too high" } as const;
    expect(panelOf({ by, state: rejected })).toEqual({
      kind: "ended",
      lines: ["Couldn't connect the wallet.", "Reason: Budget too high"],
      again,
    });
    const silent = { kind: "rejected", why: null } as const;
    expect(panelOf({ by, state: silent })).toMatchObject({
      lines: ["Couldn't connect the wallet."],
    });
    expect(
      panelOf({ by: { kind: "lexe" }, state: { kind: "expired" } }),
    ).toEqual({
      kind: "ended",
      lines: ["The request timed out before it was approved."],
      again: { kind: "connect_lexe" },
    });
    const error = { kind: "other", message: "That isn't a connection string" };
    const failed = { kind: "failed", error } as ConnectView["state"];
    // A string isn't kept: its paste shows again.
    expect(panelOf({ by: { kind: "pasted" }, state: failed })).toEqual({
      kind: "ended",
      lines: ["That isn't a connection string"],
      again: "paste",
    });
    // Another page's flow, whose wallet this one doesn't know, just closes.
    const unknown = { kind: "nwc", wallet: null } as const;
    expect(panelOf({ by: unknown, state: failed })).toMatchObject({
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
    expect(said).toBe(`Reason: ${why}`);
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
      `Reason: ${why}`,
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

  it("says staging can't charge a Lexe wallet, where the offer does", () => {
    expect(connectHint(credits())).toBeNull();
    const offer = { ...credits().offer, lexe_read_only: true };
    expect(connectHint(credits({ offer }))).toBe(
      "A Lexe wallet connects read only here, so staging can't charge it.",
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
      standing: {
        kind: "active",
        until: DEC_4,
        renews: true,
        free: false,
        breaks_at: null,
      },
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
