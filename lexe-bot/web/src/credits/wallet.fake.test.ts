// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CreditsView, FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import { chooserRows, disconnectConfirm, methodsOf } from "./methods";
import { flowPanel, walletLines, walletSummary } from "./wallet";

describe("a wallet, on the fake", () => {
  beforeEach(() => vi.resetModules());

  const until = (check: () => void) =>
    vi.waitFor(check, { timeout: 10_000, interval: 10 });

  async function start(scenario: FakeScenario) {
    const fake = await startFake(scenario);
    const credits = () => fake.views.credits as CreditsView;
    await until(() => expect(fake.views.credits).not.toBeNull());
    const panel = () => {
      const { connect, offer } = credits();
      return connect && flowPanel(connect, offer);
    };
    /** The panel's lines once ended, or its link while open. */
    const lines = () => {
      const shown = panel();
      return shown && "lines" in shown ? shown.lines : [];
    };
    const link = () => {
      const shown = panel();
      return shown?.kind === "open" ? shown.link : "";
    };
    /** Waits for the flow's state `kind`. */
    const reach = (kind: string) =>
      until(() => expect(credits().connect?.state.kind).toBe(kind));
    const wallets = () => credits().methods.wallets;
    /** What disconnecting the first wallet asks first. */
    const disconnecting = () =>
      disconnectConfirm(credits(), methodsOf(credits())[0]).body;
    return {
      ...fake,
      credits,
      panel,
      lines,
      link,
      reach,
      wallets,
      disconnecting,
    };
  }

  it("connects Lexe by its link", { timeout: 30_000 }, async () => {
    const { dispatch, credits, panel, link, reach, wallets } =
      await start("signed_in");
    expect(credits().can.connect_wallet).toBe(true);

    const how = { kind: "lexe" } as const;
    dispatch({ kind: "connect_wallet", how, replaces: null });
    await reach("open");
    expect(panel()).toMatchObject({ open: "Continue in Lexe", page: false });
    // The core draws its link as a QR code, at least 77 modules a side.
    const wasm = await import("../../wasm/lexe_bot_wasm.js");
    expect(wasm.qrCode(link())?.size).toBeGreaterThanOrEqual(77);

    // Approved in the app, it connects, and says which wallet it is.
    await reach("connected");
    expect(panel()).toBeNull();
    const id = credits().connect?.wallet;
    await until(() => expect(wallets().map((w) => w.id)).toContain(id));
    const wallet = wallets().find((w) => w.id === id)!;
    // A Lexe wallet named "Lexe" says its kind once.
    expect(wallet.name).toBe("Lexe");
    expect(walletSummary(wallet)).toMatch(/^Connected \w+ \d+/);
  });

  it("connects a wallet that approves on its page", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, credits, panel, link, reach, wallets } =
      await start("signed_in");
    const how = { kind: "nwc", wallet: "coinos" } as const;
    dispatch({ kind: "connect_wallet", how, replaces: null });
    await reach("open");
    expect(panel()).toMatchObject({
      ask: "Approve the connection on Coinos's page",
      open: "Continue in Coinos",
      page: true,
    });
    // Its page returns the user, approved, to the return page, whose query
    // finishes this flow.
    const flow = new URL(link()).searchParams.get("flow");
    const query = `?flow=${flow}&pubkey=ab&relay=wss%3A%2F%2Frelay.invalid`;
    dispatch({ kind: "wallet_returned", query });
    await reach("completing");
    expect(panel()).toEqual({
      kind: "busy",
      line: "Finishing the connection…",
    });
    expect(credits().connect?.by).toEqual({ kind: "nwc", wallet: "coinos" });
    await until(() => expect(wallets()).not.toEqual([]));
  });

  it("says a wallet refused", { timeout: 30_000 }, async () => {
    const { dispatch, panel, reach } = await start("connect_rejected");
    const how = { kind: "nwc", wallet: "alby_go" } as const;
    dispatch({ kind: "connect_wallet", how, replaces: null });
    await reach("open");
    expect(panel()).toMatchObject({
      ask: "Scan with Alby Go",
      open: "Continue in your wallet",
    });
    await reach("rejected");
    expect(panel()).toMatchObject({
      kind: "ended",
      lines: [
        expect.stringMatching(/./),
        "Try again, or choose another wallet.",
      ],
      again: how,
    });
  });

  it("says nobody approved in time", { timeout: 30_000 }, async () => {
    const { dispatch, panel, reach } = await start("connect_expires");
    const how = { kind: "lexe" } as const;
    dispatch({ kind: "connect_wallet", how, replaces: null });
    await reach("expired");
    expect(panel()).toEqual({
      kind: "ended",
      lines: [
        "The request timed out before it was approved.",
        "Try again, and approve the connection in your wallet.",
      ],
      again: how,
    });
  });

  it("connects a pasted string, and fails another", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, panel, lines, reach, wallets } = await start("signed_in");
    const pasted = (uri: string, wallet: "zeus" | null) => ({
      kind: "connect_wallet" as const,
      how: { kind: "pasted" as const, uri, wallet },
      replaces: null,
    });
    dispatch(pasted("not a string", null));
    await reach("failed");
    expect(panel()).toMatchObject({ kind: "ended", again: "paste" });
    expect(lines()[0]).not.toBe("");

    // A made-up string, as a wallet's would look.
    const uri = `nostr+walletconnect://${"ab".repeat(32)}?relay=wss://r.invalid`;
    dispatch(pasted(uri, "zeus"));
    await until(() => expect(wallets()).not.toEqual([]));
    expect(wallets()[0].kind).toBe("nwc");
  });

  it("disconnects a wallet that renews the plan", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, credits, wallets, disconnecting } =
      await start("wallet_connected");
    expect(walletLines(wallets()[0])).toEqual([]);
    expect(disconnecting()).toMatch(
      /^The plan renews with Lexe, so disconnecting ends the plan on \w+\u00a0\d+(,\u00a0\d{4})? unless you choose another payment method\. Revoke the connection in your wallet too\.$/,
    );
    dispatch({ kind: "remove_wallet", id: wallets()[0].id });
    await until(() => expect(wallets()).toEqual([]));
    expect(credits().methods.plan).toBeNull();
  });

  it("says a renewal failed, and when it's tried again", {
    timeout: 30_000,
  }, async () => {
    const { wallets, disconnecting } = await start("wallet_retrying");
    const [line, said] = walletLines(wallets()[0]);
    expect(line).toMatch(
      /^Couldn't charge the wallet for the plan\. Trying again /,
    );
    expect(said).toMatch(/^Reason: ./);
    // The plan's months ended three hours ago.
    expect(disconnecting()).toBe(
      "The plan renews with Lexe, so disconnecting ends the plan at once " +
        "unless you choose another payment method. Revoke the connection in " +
        "your wallet too.",
    );
  });

  it("offers to connect a revoked one again", { timeout: 30_000 }, async () => {
    const { credits, wallets } = await start("wallet_revoked");
    expect(walletLines(wallets()[0])).toEqual([
      expect.stringMatching(/^This connection was revoked, so lexe\.bot /),
      expect.stringMatching(/^Reason: ./),
    ]);
    expect(wallets()[0].pays).toBe(false);
    expect(credits().can.connect_wallet).toBe(true);
  });

  it("offers to connect an expired one again", {
    timeout: 30_000,
  }, async () => {
    const { credits, wallets } = await start("wallet_expired");
    expect(walletSummary(wallets()[0])).toMatch(
      /^Nostr Wallet Connect · Connected /,
    );
    expect(walletLines(wallets()[0])).toEqual([
      expect.stringMatching(/^This connection ended on \w+ \d+(, \d{4})?\. /),
    ]);
    expect(wallets()[0].pays).toBe(false);
    expect(credits().can.connect_wallet).toBe(true);
  });

  it("shows nothing of wallets where they're off", {
    timeout: 30_000,
  }, async () => {
    const { credits } = await start("no_credit");
    const rows = chooserRows(credits(), {}).map((row) => row.key);
    expect(rows).not.toContain("connect");
  });
});
