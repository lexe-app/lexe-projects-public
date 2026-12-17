// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CreditsView, FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";
import {
  disconnectNote,
  flowPanel,
  offersConnect,
  showsWallet,
  walletLines,
  walletSummary,
} from "./wallet";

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
    return { ...fake, credits, panel, lines, link, reach };
  }

  it("connects Lexe by its link", { timeout: 30_000 }, async () => {
    const { dispatch, credits, panel, link, reach } = await start("signed_in");
    expect(showsWallet(credits())).toBe(true);
    expect(offersConnect(credits())).toBe(true);

    dispatch({ kind: "connect_lexe" });
    await reach("open");
    expect(panel()).toMatchObject({ open: "Open in Lexe", page: false });
    // The core draws its link as a QR code, at least 77 modules a side.
    const wasm = await import("../../wasm/lexe_bot_wasm.js");
    expect(wasm.qrCode(link())?.size).toBeGreaterThanOrEqual(77);

    // Approved in the app, it connects, and the wallet shows instead.
    await reach("connected");
    expect(panel()).toBeNull();
    await until(() => expect(credits().wallet).not.toBeNull());
    // A Lexe wallet named "Lexe" says its kind once.
    expect(credits().wallet?.name).toBe("Lexe");
    expect(walletSummary(credits().wallet!)).toMatch(/^Connected \w+ \d+/);
    expect(offersConnect(credits())).toBe(false);
  });

  it("connects a wallet that approves on its page", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, credits, panel, link, reach } = await start("signed_in");
    dispatch({ kind: "connect_nwc", wallet: "coinos" });
    await reach("open");
    expect(panel()).toMatchObject({
      ask: "Approve the connection on Coinos's page",
      open: "Open Coinos",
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
    await until(() => expect(credits().wallet).not.toBeNull());
  });

  it("says a wallet refused", { timeout: 30_000 }, async () => {
    const { dispatch, panel, reach } = await start("connect_rejected");
    dispatch({ kind: "connect_nwc", wallet: "alby_go" });
    await reach("open");
    expect(panel()).toMatchObject({
      ask: "Scan with Alby Go",
      open: "Open in wallet",
    });
    await reach("rejected");
    expect(panel()).toMatchObject({
      kind: "ended",
      lines: [
        "Couldn't connect the wallet.",
        expect.stringMatching(/^Reason: ./),
      ],
      again: { kind: "connect_nwc", wallet: "alby_go" },
    });
  });

  it("says nobody approved in time", { timeout: 30_000 }, async () => {
    const { dispatch, panel, reach } = await start("connect_expires");
    dispatch({ kind: "connect_lexe" });
    await reach("expired");
    expect(panel()).toEqual({
      kind: "ended",
      lines: ["The request timed out before it was approved."],
      again: { kind: "connect_lexe" },
    });
  });

  it("connects a pasted string, and fails another", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, credits, panel, lines, reach } = await start("signed_in");
    dispatch({ kind: "paste_wallet", uri: "not a string", wallet: null });
    await reach("failed");
    expect(panel()).toMatchObject({ kind: "ended", again: "paste" });
    expect(lines()[0]).not.toBe("");

    // A made-up string, as a wallet's would look.
    const uri = `nostr+walletconnect://${"ab".repeat(32)}?relay=wss://r.invalid`;
    dispatch({ kind: "paste_wallet", uri, wallet: "zeus" });
    await until(() => expect(credits().wallet).not.toBeNull());
    expect(credits().wallet?.kind).toBe("nwc");
  });

  it("disconnects a wallet that renews the plan", {
    timeout: 30_000,
  }, async () => {
    const { dispatch, credits } = await start("wallet_connected");
    expect(walletLines(credits().wallet!)).toEqual([]);
    expect(disconnectNote(credits())).toMatch(
      /^The plan then ends on \w+ \d+(, \d{4})? unless you pay another way\.$/,
    );
    dispatch({ kind: "disconnect_wallet" });
    await until(() => expect(credits().wallet).toBeNull());
    expect(offersConnect(credits())).toBe(true);
  });

  it("says a renewal failed, and when it's tried again", {
    timeout: 30_000,
  }, async () => {
    const { credits } = await start("wallet_retrying");
    const [line, said] = walletLines(credits().wallet!);
    expect(line).toMatch(/^Couldn't charge it for the plan\. Trying again /);
    expect(said).toMatch(/^Reason: ./);
    expect(offersConnect(credits())).toBe(false);
    // The plan's months ended three hours ago.
    expect(disconnectNote(credits())).toBe(
      "The plan then ends at once unless you pay another way.",
    );
  });

  it("offers to connect a revoked one again", { timeout: 30_000 }, async () => {
    const { credits } = await start("wallet_revoked");
    expect(walletLines(credits().wallet!)).toEqual([
      expect.stringMatching(/^This connection was revoked, so lexe\.bot /),
      expect.stringMatching(/^Reason: ./),
    ]);
    expect(offersConnect(credits())).toBe(true);
    // A wallet that can't pay leaves the plan's renewal on: disconnecting
    // ends it.
    expect(disconnectNote(credits())).not.toBeNull();
  });

  it("offers to connect an expired one again", {
    timeout: 30_000,
  }, async () => {
    const { credits } = await start("wallet_expired");
    expect(walletSummary(credits().wallet!)).toMatch(
      /^Nostr Wallet Connect · Connected /,
    );
    expect(walletLines(credits().wallet!)).toEqual([
      expect.stringMatching(/^This connection ended on \w+ \d+(, \d{4})?\. /),
    ]);
    expect(offersConnect(credits())).toBe(true);
    // It still renews the plan, which disconnecting ends.
    expect(disconnectNote(credits())).not.toBeNull();
  });

  it("shows nothing of wallets where they're off", {
    timeout: 30_000,
  }, async () => {
    const { credits } = await start("no_credit");
    expect(showsWallet(credits())).toBe(false);
  });
});
