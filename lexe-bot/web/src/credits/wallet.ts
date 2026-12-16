/**
 * The account's Lightning wallet, which lexe.bot charges for the plan and
 * top-ups, and connecting one: by Lexe, by Nostr Wallet Connect (NWC), or by
 * a pasted connection string. The wallet card's words.
 */

import type {
  ConnectBy,
  ConnectState,
  ConnectView,
  CreditsView,
  Intent,
  NwcWallet,
  WalletView,
} from "../../wasm/lexe_bot_wasm.js";
import { pageUrl } from "../chat/markdown";
import { day, dayAndTime, time } from "../lib/format";

/** An NWC wallet in the picker. */
export type NwcOption = { id: NwcWallet; name: string } & (
  | { flow: "page" | "app" }
  | { flow: "paste"; hint: string }
);

/**
 * The NWC wallets, named, ordered and run as lexe-router's picker, by what
 * each can do: approve a connection on its web `page`, in a tab, or in its
 * `app`, either by `connect_nwc`; or make a connection string to `paste`,
 * as its `hint` says.
 */
export const NWC_WALLETS: NwcOption[] = [
  { id: "coinos", name: "Coinos", flow: "page" },
  { id: "alby", name: "Alby Hub", flow: "page" },
  { id: "alby_go", name: "Alby Go", flow: "app" },
  {
    id: "zeus",
    name: "Zeus",
    flow: "paste",
    hint:
      "In Zeus, open Tools → Nostr Wallet Connect service, create a " +
      "connection and copy it.",
  },
  {
    id: "primal",
    name: "Primal",
    flow: "paste",
    hint:
      "In Primal, open Settings → Wallet → Connected Apps, create a " +
      "connection and copy it.",
  },
  {
    id: "other",
    name: "Other wallet",
    flow: "paste",
    hint: "Create a connection for lexe.bot in your wallet and paste it here.",
  },
];

/** What connects a wallet again: Lexe's flow, or an NWC wallet's. */
export type ConnectIntent = Extract<
  Intent,
  { kind: "connect_lexe" | "connect_nwc" }
>;

/** What a flow shows in the wallet options' place. */
export type FlowPanel =
  /** Under way, with nothing to do. */
  | { kind: "busy"; line: string }
  /**
   * Waiting for the user's approval, until `expires_at` (unix ms): `link`
   * as a QR code to scan, or a wallet's `page` to approve on, which `open`
   * opens, as `ask` says. `grants` says what approving lets lexe.bot do.
   */
  | {
      kind: "open";
      link: string;
      ask: string;
      grants: string[];
      expires_at: number;
      open: string;
      page: boolean;
    }
  /**
   * Waiting for the user's approval at a web address that isn't plain,
   * which may open another host than it reads as, so the flow neither
   * shows nor opens it.
   */
  | { kind: "withheld"; line: string }
  /**
   * Ended without a wallet; `again` starts the same flow, or the paste
   * again, as no string is kept; none for a flow another page started.
   */
  | { kind: "ended"; lines: string[]; again: ConnectIntent | "paste" | null };

/** Whether the card shows: wallets are on here, or one is connected. */
export function showsWallet({ wallet, can }: CreditsView): boolean {
  return can.connect_wallet || wallet !== null;
}

/**
 * Whether the card offers to connect a wallet: none is connected, or the
 * one connected can't be charged until it is connected again.
 */
export function offersConnect({ wallet, can }: CreditsView): boolean {
  const kind = wallet?.standing.kind;
  return (
    can.connect_wallet && (!kind || kind === "revoked" || kind === "expired")
  );
}

/** The flow's panel, or null once connected, as the wallet then shows. */
export function flowPanel(
  { by, state }: ConnectView,
  offer: CreditsView["offer"],
): FlowPanel | null {
  const ended = (lines: string[]): FlowPanel => ({
    kind: "ended",
    lines,
    again: connectAgain(by),
  });
  switch (state.kind) {
    case "starting":
      return { kind: "busy", line: "Starting…" };
    case "completing":
      return { kind: "busy", line: "Finishing the connection…" };
    case "open":
      return openFlow(by, state, offer);
    case "connected":
      return null;
    case "rejected": {
      const why = state.why ? [`The wallet said: ${state.why}`] : [];
      return ended(["The wallet refused the connection.", ...why]);
    }
    case "expired":
      return ended(["The request ran out before it was approved."]);
    case "failed":
      return ended([state.error.message]);
  }
}

/** An open flow's panel: its words, and how its link opens. */
function openFlow(
  by: ConnectBy,
  { link, expires_at: expires_secs }: Extract<ConnectState, { kind: "open" }>,
  { lexe_read_only }: CreditsView["offer"],
): FlowPanel {
  const web = /^https?:/i.test(link);
  if (web && !pageUrl(link)) {
    const line =
      "This connection's link isn't a plain web address, so this app " +
      "won't open it.";
    return { kind: "withheld", line };
  }
  const expires_at = expires_secs * 1000;
  const grants = by.kind === "lexe" ? lexeGrants(lexe_read_only) : NWC_GRANTS;
  // A wallet with no name of its own is the user's.
  const wallet = by.kind === "nwc" && by.wallet !== "other" ? by.wallet : null;
  const name = NWC_WALLETS.find((w) => w.id === wallet)?.name ?? "your wallet";

  // An NWC wallet's web page, rather than a link for its app.
  if (by.kind === "nwc" && web) {
    return {
      kind: "open",
      link,
      ask: `Approve the connection on ${name}'s page`,
      grants,
      expires_at,
      open: `Open ${name}`,
      page: true,
    };
  }
  const app = by.kind === "lexe" ? "the Lexe app" : name;
  return {
    kind: "open",
    link,
    ask: `Scan with ${app}`,
    grants,
    expires_at,
    open: by.kind === "lexe" ? "Open in Lexe" : "Open in wallet",
    page: false,
  };
}

/** What approving lets lexe.bot do with an NWC wallet. */
const NWC_GRANTS = [
  "lexe.bot can charge this wallet for your plan and any top-ups you buy",
  "You won't have to approve each payment",
  "You can limit it with a budget in the wallet. Most wallets count fees " +
    "toward it, so leave a little room",
  "Nothing is charged when you approve",
];

/**
 * What approving lets lexe.bot do with a Lexe wallet, which asks for a
 * monthly budget and counts fees toward it.
 */
function lexeGrants(readOnly: boolean): string[] {
  if (readOnly) {
    return [
      "lexe.bot can see your Lexe wallet and its balance",
      "It can't charge the wallet, as this is staging",
    ];
  }
  return [
    "lexe.bot can charge your Lexe wallet for your plan and any top-ups you buy",
    "You won't have to approve each payment",
    "It can't charge more than the monthly budget you approve, fees included",
    "Nothing is charged when you approve",
  ];
}

/** When an open flow expires: `QR code expires in 9 minutes (at 3:12 PM)`. */
export function expiryLine(
  { page, expires_at }: Extract<FlowPanel, { kind: "open" }>,
  now = Date.now(),
): string {
  const what = page ? "This request" : "QR code";
  const left = expires_at - now;
  const minutes = Math.round(left / 60_000);
  const wait =
    left < 60_000
      ? "less than a minute"
      : `${minutes} ${minutes === 1 ? "minute" : "minutes"}`;
  return `${what} expires in ${wait} (at ${time(expires_at)})`;
}

/** What starts flow `by` again: its intent, or the paste. */
function connectAgain(by: ConnectBy): ConnectIntent | "paste" | null {
  switch (by.kind) {
    case "lexe":
      return { kind: "connect_lexe" };
    case "nwc":
      return by.wallet && { kind: "connect_nwc", wallet: by.wallet };
    case "pasted":
      return "paste";
  }
}

/**
 * The wallet's kind, unless its name says it, and when it connected:
 * `Nostr Wallet Connect · Connected Nov 2`.
 */
export function walletSummary(wallet: WalletView, now = Date.now()): string {
  const kind = { lexe: "Lexe", nwc: "Nostr Wallet Connect", other: null }[
    wallet.kind
  ];
  const connected = `Connected ${day(wallet.connected_at * 1000, { now })}`;
  const named = kind?.toLowerCase() === wallet.name.toLowerCase();
  return kind && !named ? `${kind} · ${connected}` : connected;
}

/** What the wallet's connection and its standing say, under its name. */
export function walletLines(wallet: WalletView, now = Date.now()): string[] {
  const { expires_at, standing } = wallet;
  const date = (at: number) => day(at * 1000, { now });
  const lines: string[] = [];
  if (expires_at !== null && standing.kind !== "expired") {
    lines.push(`Its connection ends ${date(expires_at)}.`);
  }
  const said = (why: string) => (why ? [`The wallet said: ${why}`] : []);
  const again = "Connect the wallet again to pay with it.";
  switch (standing.kind) {
    case "retrying": {
      const at = standing.at * 1000;
      const retry = `Trying again ${dayAndTime(at, { now })}.`;
      lines.push(`Couldn't charge it for the plan. ${retry}`);
      lines.push(...said(standing.why));
      break;
    }
    case "revoked":
      lines.push(
        `This connection was revoked, so lexe.bot can't charge it. ${again}`,
      );
      lines.push(...said(standing.why));
      break;
    case "expired": {
      const ended =
        expires_at === null
          ? "This connection has ended."
          : `This connection ended on ${date(expires_at)}.`;
      lines.push(`${ended} ${again}`);
      break;
    }
    case "read_only":
      lines.push("Read only: staging can't charge a Lexe wallet.");
      break;
  }
  return lines;
}

/** Under the wallets to connect: that staging can't charge Lexe's. */
export function connectHint({ offer }: CreditsView): string | null {
  return offer.lexe_read_only
    ? "A Lexe wallet connects read only here, so staging can't charge it."
    : null;
}

/**
 * Under how to make a connection string: most wallets count a payment's fees
 * toward its budget.
 */
export const BUDGET_HINT = "If you set a budget, leave a little room for fees.";

/** Beside "Disconnect", while the wallet renews the plan: what follows. */
export function disconnectNote(
  { plan }: CreditsView,
  now = Date.now(),
): string | null {
  if (plan?.renews_by !== "wallet") return null;
  const until = plan.paid_until * 1000;
  const ends = until > now ? `on ${day(until, { now })}` : "at once";
  return `The plan then ends ${ends} unless you pay another way.`;
}
