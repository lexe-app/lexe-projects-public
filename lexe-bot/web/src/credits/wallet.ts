/**
 * The account's Lightning wallets, which lexe.bot charges for the plan and
 * extra credits, and connecting one: by Lexe, by Nostr Wallet Connect (NWC),
 * or by a pasted connection string. A wallet's words, in the Payment
 * methods panel and the choosers.
 */

import type {
  ConnectBy,
  ConnectHow,
  ConnectState,
  ConnectView,
  CreditsView,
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
 * `app`, either by `connect_wallet`; or make a connection string to `paste`,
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
      "connection and copy the connection string.",
  },
  {
    id: "primal",
    name: "Primal",
    flow: "paste",
    hint:
      "In Primal, open Settings → Wallet → Connected Apps, create a " +
      "connection and copy the connection string.",
  },
  {
    id: "other",
    name: "Other wallet",
    flow: "paste",
    hint:
      "Create a connection for lexe.bot in your wallet, and paste the " +
      "connection string here.",
  },
];

/** How a flow connects a wallet: Lexe's flow, or an NWC wallet's. */
export type FlowHow = Exclude<ConnectHow, { kind: "pasted" }>;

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
  | { kind: "ended"; lines: string[]; again: FlowHow | "paste" | null };

/** The flow's panel, or null once connected, as the wallet then shows. */
export function flowPanel(
  { by, state }: ConnectView,
  offer: CreditsView["offer"],
): FlowPanel | null {
  // The next step goes last, and only where the flow can start again.
  const ended = (lines: string[], next?: string): FlowPanel => {
    const again = connectAgain(by);
    const shown = again && next ? [...lines, next] : lines;
    return { kind: "ended", lines: shown, again };
  };
  switch (state.kind) {
    case "starting":
      return { kind: "busy", line: "Starting…" };
    case "completing":
      return { kind: "busy", line: "Finishing the connection…" };
    case "open":
      return openFlow(by, state, offer);
    case "connected":
      return null;
    case "rejected":
      return ended(
        [state.why ?? "Couldn't connect the wallet."],
        "Try again, or choose another wallet.",
      );
    case "expired":
      return ended(
        ["The request timed out before it was approved."],
        "Try again, and approve the connection in your wallet.",
      );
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
      "doesn't open the link.";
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
      open: `Continue in ${name}`,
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
    // Its link may open another app than the one picked.
    open: by.kind === "lexe" ? "Continue in Lexe" : "Continue in your wallet",
    page: false,
  };
}

/**
 * What approving lets lexe.bot do with an NWC wallet. It says nothing of the
 * wallet's own features, such as a budget, as those aren't ours to promise.
 */
const NWC_GRANTS = [
  "lexe.bot can charge this wallet for your plan and any extra credits you " +
    "buy",
  "You won't have to approve each payment",
  "Nothing is charged yet",
];

/**
 * What approving lets lexe.bot do with a Lexe wallet, which asks for a
 * monthly budget and counts fees toward it.
 */
function lexeGrants(readOnly: boolean): string[] {
  if (readOnly) {
    return [
      "lexe.bot can see your Lexe wallet and the wallet's balance",
      "lexe.bot can't charge the wallet on staging",
    ];
  }
  return [
    "lexe.bot can charge your Lexe wallet for your plan and any extra " +
      "credits you buy",
    "You won't have to approve each payment",
    "lexe.bot can't charge more than the monthly budget you approve, fees " +
      "included",
    "Nothing is charged yet",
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

/** What starts flow `by` again: its wallet's flow, or the paste. */
function connectAgain(by: ConnectBy): FlowHow | "paste" | null {
  switch (by.kind) {
    case "lexe":
      return { kind: "lexe" };
    case "nwc":
      return by.wallet && { kind: "nwc", wallet: by.wallet };
    case "pasted":
      return "paste";
  }
}

/**
 * How "Connect again" connects `wallet`: Lexe's flow, or its NWC wallet's
 * by its name, numbered or not, as `Alby Hub 2`; else `paste`, whose
 * wallets the user picks from, as for a string pasted or a kind this
 * version doesn't know.
 */
export function againHow(wallet: WalletView): FlowHow | "paste" {
  if (wallet.kind === "lexe") return { kind: "lexe" };
  const name = wallet.name.replace(/ \d+$/, "");
  const nwc = NWC_WALLETS.find((option) => option.name === name);
  return nwc && nwc.flow !== "paste"
    ? { kind: "nwc", wallet: nwc.id }
    : "paste";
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

/**
 * The line on why a wallet or a payment failed, if known. The words may be
 * the wallet's, Stripe's or the server's, so the line names none.
 */
export function reason(why: string | null): string[] {
  return why ? [`Reason: ${why}`] : [];
}

/** What the wallet's connection and its standing say, under its name. */
export function walletLines(wallet: WalletView, now = Date.now()): string[] {
  const { expires_at, standing } = wallet;
  const date = (at: number) => day(at * 1000, { now });
  const lines: string[] = [];
  if (expires_at !== null && standing.kind !== "expired") {
    lines.push(`This connection ends on ${date(expires_at)}.`);
  }
  const again = "To pay with the wallet, connect the wallet again.";
  switch (standing.kind) {
    case "retrying": {
      const at = standing.at * 1000;
      const retry = `Trying again ${dayAndTime(at, { now })}.`;
      lines.push(`Couldn't charge the wallet for the plan. ${retry}`);
      lines.push(...reason(standing.why));
      break;
    }
    case "revoked":
      lines.push(
        "This connection was revoked, so lexe.bot can't charge the wallet. " +
          again,
      );
      lines.push(...reason(standing.why));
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
