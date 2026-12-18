// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ConnectView,
  CreditsView,
  MethodsView,
  WalletView,
} from "../../wasm/lexe_bot_wasm.js";
import { activePlan, creditsView, VISA, walletView } from "../test/credits";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";
import MethodsPanel from "./MethodsPanel.svelte";
import { followCredits, forgetPlaces } from "./places.svelte";
import { handBack, walletTab } from "./walletTab";

const sent = vi.hoisted(() => [] as unknown[]);
vi.mock("../lib/views.svelte", () => ({
  dispatch: (intent: unknown) => sent.push(intent),
  onAccountGone: () => () => {},
}));
// A code of one dark module, for a QR code to draw.
vi.mock("../lib/client", () => ({
  qrCode: () => ({ size: 1, dark: [true] }),
  endWallet: null,
}));
const confirmed = vi.hoisted(() => ({ answer: true, asked: [] as unknown[] }));
vi.mock("../ui/confirm", () => ({
  confirmDialog: async (options: unknown) => {
    confirmed.asked.push(options);
    return confirmed.answer;
  },
}));

const DEC_4 = Date.UTC(2026, 11, 4, 12) / 1000;
/** The clock held where a test reads it: the day before `DEC_4`. */
const NOW = Date.UTC(2026, 11, 3, 12);

/** An active plan, with no method yet, which only a wallet can be. */
function credits(change: Partial<CreditsView> = {}): CreditsView {
  const base = creditsView(null, { plan: activePlan(DEC_4) });
  return {
    ...base,
    can: { ...base.can, add_card: false, connect_wallet: true },
    ...change,
  };
}

/** Wallets `wallets`, the first of which pays for the plan. */
const withWallets = (...wallets: WalletView[]) =>
  credits({
    methods: {
      card: null,
      wallets,
      plan: { kind: "wallet", id: wallets[0].id },
      top_up: null,
    },
  });

/** A flow, started from no wallet's row. */
const flow = (by: ConnectView["by"], state: ConnectView["state"]) =>
  credits({ connect: { by, state, replaces: null, wallet: null } });

/** The panel, its way to add a wallet open. */
function adding(start = credits()) {
  const panel = render(MethodsPanel, { credits: start });
  panel.click("Add a payment method");
  return panel;
}

describe("the payment methods", () => {
  let open: ReturnType<typeof vi.fn>;
  beforeEach(() => {
    forgetPlaces();
    sent.length = 0;
    confirmed.answer = true;
    confirmed.asked.length = 0;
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

  it("lists each method, what it pays for, and its card on Stripe", () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
    const methods: MethodsView = {
      card: VISA,
      wallets: [walletView(1), walletView(2, { name: "Coinos" })],
      plan: { kind: "wallet", id: 1 },
      top_up: { kind: "card" },
    };
    const { target, text, control, click, set } = render(MethodsPanel, {
      credits: credits({ methods }),
    });
    const rows = [...target.querySelectorAll(".method")].map((row) =>
      row.textContent?.replace(/\s+/g, " ").trim(),
    );
    expect(rows).toEqual([
      "Alby Hub Plan Nostr Wallet Connect · Connected Nov 2 Disconnect",
      "Coinos Nostr Wallet Connect · Connected Nov 2 Disconnect",
      "Visa ending in 4242 Extra credits Card, through Stripe Manage on Stripe",
    ]);
    // Another wallet may still connect.
    expect(text()).toContain("Add a payment method");

    // The portal opens in the click's tab, and shows under the card.
    click("Manage on Stripe");
    expect(sent).toEqual([{ kind: "open_portal" }]);
    expect(open).toHaveBeenCalledWith("about:blank", "_blank");
    const url = "https://portal.invalid/";
    set({ credits: credits({ methods, portal: { kind: "ready", url } }) });
    expect(control("Manage on Stripe").getAttribute("href")).toBe(url);
    click("Close");
    expect(sent.at(-1)).toEqual({ kind: "dismiss_payment" });
  });

  it("says when there are none, and what they wait for", () => {
    const none = render(MethodsPanel, { credits: credits() });
    expect(none.lines()).toEqual(["None yet."]);
    const noPlan = render(MethodsPanel, { credits: credits({ plan: null }) });
    expect(noPlan.lines()).toEqual([
      "None yet. You can add a payment method now, or when you start the plan.",
    ]);
  });

  it("disconnects a wallet once confirmed, saying if the plan then ends", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(NOW);
    const { target, click, set } = render(MethodsPanel, {
      credits: withWallets(walletView(1), walletView(2, { name: "Coinos" })),
    });
    confirmed.answer = false;
    click("Disconnect");
    await turns();
    expect(sent).toEqual([]);
    expect(confirmed.asked).toEqual([
      {
        title: "Disconnect Alby Hub?",
        body:
          "The plan renews with Alby Hub, so disconnecting ends the plan on " +
          "Dec\u00a04 unless you choose another payment method. Revoke the " +
          "connection in your wallet too.",
        confirmLabel: "Disconnect",
      },
    ]);
    confirmed.answer = true;
    click("Disconnect");
    await vi.waitFor(() =>
      expect(sent).toEqual([{ kind: "remove_wallet", id: 1 }]),
    );

    // Its button waits while the core removes it.
    set({
      credits: {
        ...withWallets(walletView(1), walletView(2, { name: "Coinos" })),
        changing: { kind: "remove_wallet", id: 1 },
      },
    });
    const disconnects = target.querySelectorAll(".actions button");
    expect(disconnects[0].getAttribute("aria-disabled")).toBe("true");
    expect(disconnects[1].getAttribute("aria-disabled")).toBe("false");
  });

  it("adds a card on Stripe's page", () => {
    const base = credits();
    const { target, click } = adding({
      ...base,
      can: { ...base.can, add_card: true },
    });
    const names = [...target.querySelectorAll(".row .name")].map(
      (name) => name.textContent,
    );
    expect(names).toEqual(["Add a card", "Connect a wallet"]);
    click("Continue to Stripe");
    expect(sent).toEqual([{ kind: "add_card" }]);
    expect(open).toHaveBeenCalledWith("about:blank", "_blank");
  });

  it("closes the way to add one", () => {
    const { text, click } = adding();
    click("Cancel");
    expect(text()).not.toContain("Connect a wallet");
    expect(text()).toContain("Add a payment method");
  });

  it("offers each way to connect a wallet", () => {
    const { text, lines, click } = adding();
    expect(lines()).toContain(
      "Connect a Lightning wallet to let lexe.bot charge the wallet.",
    );
    expect(text()).not.toContain("Connection string");
    click("Lexe");
    click("Alby Go");
    expect(sent).toEqual([
      { kind: "connect_wallet", how: { kind: "lexe" }, replaces: null },
      {
        kind: "connect_wallet",
        how: { kind: "nwc", wallet: "alby_go" },
        replaces: null,
      },
    ]);
    // Neither approves on a page, which would need a tab.
    expect(open).not.toHaveBeenCalled();
  });

  it("opens a tab on the click for a wallet's page", () => {
    const { click } = adding();
    click("Coinos");
    click("Alby Hub");
    expect(open.mock.calls).toEqual([
      ["about:blank", "_blank"],
      ["about:blank", "_blank"],
    ]);
    expect(sent.map((intent) => (intent as { how: unknown }).how)).toEqual([
      { kind: "nwc", wallet: "coinos" },
      { kind: "nwc", wallet: "alby" },
    ]);
  });

  it("opens the paste of a wallet that makes a string", () => {
    const { lines, text, click } = adding();
    const pasteLines = (name: string, hint: string) => {
      click(name);
      expect(lines()).toContain(hint);
      expect(lines()).toContain(
        "A connection string lets lexe.bot spend from the wallet. The string " +
          "goes to lexe.bot and is not kept on this device.",
      );
    };
    pasteLines(
      "Zeus",
      "In Zeus, open Tools → Nostr Wallet Connect service, create a " +
        "connection and copy the connection string.",
    );
    pasteLines(
      "Primal",
      "In Primal, open Settings → Wallet → Connected Apps, create a " +
        "connection and copy the connection string.",
    );
    pasteLines(
      "Other wallet",
      "Create a connection for lexe.bot in your wallet, and paste the " +
        "connection string here.",
    );
    // Picking it again closes it.
    click("Other wallet");
    expect(text()).not.toContain("paste it here");
    expect(sent).toEqual([]);
  });

  it("sends a pasted string, and keeps nothing of it", () => {
    const { target, click } = adding();
    click("Primal");
    const field = target.querySelector<HTMLInputElement>("input.secret")!;
    expect(field.autocomplete).toBe("off");

    const typed = "a made-up string";
    field.value = typed;
    field.dispatchEvent(new Event("input"));
    flushSync();

    // Sent, it leaves the field in the same handler.
    let left: string | null = null;
    field.form!.addEventListener("submit", () => {
      left = field.value;
    });
    field.form!.requestSubmit();
    expect(sent).toEqual([
      {
        kind: "connect_wallet",
        how: { kind: "pasted", uri: typed, wallet: "primal" },
        replaces: null,
      },
    ]);
    expect(left).toBe("");
  });

  it("hides the string as it's typed", () => {
    const field = (masks: boolean) => {
      vi.stubGlobal("CSS", { supports: () => masks });
      forgetPlaces();
      const { target, click } = adding();
      click("Zeus");
      return target.querySelector<HTMLInputElement>("input.secret")!;
    };
    // Masked, where the browser can, so no password manager offers to keep
    // it; else a password's field.
    expect(field(true).type).toBe("text");
    expect(field(false).type).toBe("password");
    vi.unstubAllGlobals();
  });

  it("shows Lexe's link as a QR code, to scan or open", () => {
    vi.useFakeTimers({ now: DEC_4 * 1000 - 9.6 * 60_000 });
    const link = "https://connect.invalid/lexe/1";
    const state = { kind: "open", link, expires_at: DEC_4 } as const;
    const { target, text, lines, control, click } = render(MethodsPanel, {
      credits: flow({ kind: "lexe" }, state),
    });
    expect(target.querySelector("svg[role=img]")).not.toBeNull();
    expect(lines()).toContain("Scan with the Lexe app");
    expect(lines()).toContainEqual(
      expect.stringMatching(
        /^QR code expires in 10 minutes \(at \d{1,2}:\d\d [AP]M\)$/,
      ),
    );
    const grants = [...target.querySelectorAll(".grants li")];
    expect(grants.map((grant) => grant.textContent?.trim())).toEqual([
      "lexe.bot can charge your Lexe wallet for your plan and any extra " +
        "credits you buy",
      "You won't have to approve each payment",
      "lexe.bot can't charge more than the monthly budget you approve, fees " +
        "included",
      "Nothing is charged yet",
    ]);
    // It counts down, which a screen reader isn't told each time.
    vi.advanceTimersByTime(60_000);
    flushSync();
    expect(text()).toContain("QR code expires in 9 minutes");
    const hint = target.querySelector(".head .hint");
    expect(hint?.getAttribute("aria-live")).toBe("off");
    expect(control("Continue in Lexe").getAttribute("href")).toBe(link);
    click("Cancel");
    expect(sent).toEqual([{ kind: "dismiss_connect" }]);
  });

  it("opens a wallet's page from its link", () => {
    const link = "https://wallet.invalid/apps/new?flow=1";
    const state = { kind: "open", link, expires_at: DEC_4 } as const;
    const { target, text, control } = render(MethodsPanel, {
      credits: flow({ kind: "nwc", wallet: "alby" }, state),
    });
    expect(target.querySelector("svg[role=img]")).toBeNull();
    expect(text()).toContain("Approve the connection on Alby Hub's page");
    expect(text()).toContain("This request expires in");
    const page = control("Continue in Alby Hub");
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
    const { target, lines, click, set } = adding();
    click("Coinos");
    const tab = open.mock.results[0].value;
    const withheld = flow(coinos, { kind: "open", link, expires_at: DEC_4 });
    set({ credits: withheld });
    followCredits(withheld);
    expect(lines()).toContain(
      "This connection's link isn't a plain web address, so this app doesn't " +
        "open the link.",
    );
    // No QR code and no link, and the click's tab closes where it was.
    expect(target.querySelector("svg[role=img]")).toBeNull();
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

    /** Picks Coinos, whose page then opens: its tab, and the panel. */
    function openCoinos() {
      const panel = adding();
      panel.click("Coinos");
      panel.set({ credits: opened });
      followCredits(opened);
      const tab = open.mock.results[0].value;
      expect(tab.opener).toBeNull();
      expect(tab.location.href).toBe(link);
      return { ...panel, tab };
    }

    it("takes its return page's query, and closes it", async () => {
      const { tab } = openCoinos();
      expect(await handBack(query)).toBe(true);
      expect(sent.at(-1)).toEqual({ kind: "wallet_returned", query });
      expect(tab.close).toHaveBeenCalled();
    });

    it("closes, and stops listening, once the flow ends", async () => {
      const { tab } = openCoinos();
      followCredits(flow(coinos, { kind: "expired" }));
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
    const starting = render(MethodsPanel, {
      credits: flow({ kind: "lexe" }, { kind: "starting" }),
    });
    expect(starting.lines()).toContain("Starting…");
    expect(starting.text()).not.toContain("Lexe Coinos");
    const completing = render(MethodsPanel, {
      credits: flow({ kind: "nwc", wallet: null }, { kind: "completing" }),
    });
    expect(completing.lines()).toContain("Finishing the connection…");
  });

  it("tries a refused flow again, or closes it", () => {
    const rejected = { kind: "rejected", why: "No budget" } as const;
    const { lines, click } = render(MethodsPanel, {
      credits: flow({ kind: "nwc", wallet: "zeus" }, rejected),
    });
    expect(lines()).toContain("No budget");
    click("Try again");
    click("Close");
    expect(sent).toEqual([
      {
        kind: "connect_wallet",
        how: { kind: "nwc", wallet: "zeus" },
        replaces: null,
      },
      { kind: "dismiss_connect" },
    ]);
  });

  it("asks for a string again, as none is kept", () => {
    const { target, lines, click, set } = adding();
    click("Zeus");
    const field = target.querySelector<HTMLInputElement>("input.secret")!;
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
        "connection and copy the connection string.",
    );
    expect(target.querySelector<HTMLInputElement>("input.secret")?.value).toBe(
      "",
    );
  });

  it("only closes a flow another page started", () => {
    const expired = { kind: "expired" } as const;
    const { control, click } = render(MethodsPanel, {
      credits: flow({ kind: "nwc", wallet: null }, expired),
    });
    expect(() => control("Try again")).toThrow();
    click("Close");
    expect(sent).toEqual([{ kind: "dismiss_connect" }]);
  });

  it("offers Lexe, saying it connects read only, where it does", () => {
    const offer = { ...credits().offer, lexe_read_only: true };
    const { lines, click } = adding(credits({ offer }));
    expect(lines()).toContain(
      "A Lexe wallet connects read only here, so staging can't charge it.",
    );
    click("Lexe");
    expect(sent).toEqual([
      { kind: "connect_wallet", how: { kind: "lexe" }, replaces: null },
    ]);
  });

  it("shows a Lexe wallet read alone, without connecting again", () => {
    const readOnly = walletView(1, {
      kind: "lexe",
      name: "Lexe",
      standing: { kind: "read_only" },
      pays: false,
    });
    const { lines, text } = render(MethodsPanel, {
      credits: withWallets(readOnly),
    });
    expect(lines()).toContain("Read only: staging can't charge a Lexe wallet.");
    expect(text()).not.toContain("Connect again");
  });

  it("offers no new connection for a charge that failed", () => {
    const retrying = walletView(1, {
      standing: { kind: "retrying", why: "No budget", at: DEC_4 },
    });
    const { lines, text } = render(MethodsPanel, {
      credits: withWallets(retrying),
    });
    expect(lines()).toContain("Reason: No budget");
    expect(text()).not.toContain("Connect again");
  });

  it("connects a revoked wallet again under its row", () => {
    const revoked = walletView(1, {
      kind: "lexe",
      name: "Lexe",
      standing: { kind: "revoked", why: "Revoked" },
      pays: false,
    });
    const { target, lines, click, set } = render(MethodsPanel, {
      credits: withWallets(revoked),
    });
    expect(lines()).toContain(
      "This connection was revoked, so lexe.bot can't charge the wallet. " +
        "To pay with the wallet, connect the wallet again.",
    );
    click("Connect again");
    expect(sent).toEqual([
      { kind: "connect_wallet", how: { kind: "lexe" }, replaces: 1 },
    ]);
    const starting = {
      ...withWallets(revoked),
      connect: {
        by: { kind: "lexe" },
        state: { kind: "starting" },
        replaces: 1,
        wallet: null,
      },
    } as const;
    set({ credits: starting });
    const under = target.querySelector(".method .under");
    expect(under?.textContent).toContain("Starting…");
    expect(lines()).not.toContain("None yet.");
  });

  it("asks a pasted wallet's string again under its row", () => {
    const pasted = walletView(1, {
      name: "Zeus",
      standing: { kind: "expired" },
      pays: false,
    });
    const { target, click } = render(MethodsPanel, {
      credits: withWallets(pasted),
    });
    click("Connect again");
    expect(sent).toEqual([]);
    const under = target.querySelector(".method .under")!;
    // The wallets to pick from, as no string is kept.
    expect(under.textContent).toContain("Lexe");
    expect(under.textContent).toContain("Other wallet");
    click("Zeus");
    const field = under.querySelector<HTMLInputElement>("input.secret")!;
    field.value = "a made-up string";
    field.dispatchEvent(new Event("input"));
    flushSync();
    field.form!.requestSubmit();
    expect(sent).toEqual([
      {
        kind: "connect_wallet",
        how: { kind: "pasted", uri: "a made-up string", wallet: "zeus" },
        replaces: 1,
      },
    ]);
    click("Cancel");
    expect(target.querySelector(".method .under")).toBeNull();
  });
});
