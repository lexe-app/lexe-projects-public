/**
 * The user's mail and calendar, connected to a home at a provider: what the
 * agent's offer to connect one says, how the home's flow that connects one
 * shows, and what Settings says of each connection.
 */

import type {
  ConnectableView,
  ConnectFlowView,
  ConnectionProvider,
  ConnectionView,
  Grant,
  HomeView,
  Secret,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { listed, sentence } from "../lib/format";
import type { ConfirmOptions } from "../ui/confirm";

export function providerName(provider: ConnectionProvider): string {
  switch (provider) {
    case "google":
      return "Google";
    case "microsoft":
      return "Microsoft";
    case "dropbox":
      return "Dropbox";
    case "unknown":
      return "Another provider";
  }
}

/** What an offer of a grant is called, and its icon. */
export const OFFERS = {
  mail: {
    title: "Connect your mail",
    icon: "mail",
  },
  calendar: {
    title: "Connect your calendar",
    icon: "calendar",
  },
  files: {
    title: "Connect your files",
    icon: "folder",
  },
} as const satisfies Record<Grant, { title: string; icon: string }>;

/**
 * What the agent may do with `grant` once it is connected. Of mail,
 * `settings` say it, as their send setting decides whether the agent asks
 * before it sends any; null until they are read.
 */
export function offerLine(
  grant: Grant,
  settings: SettingsView | null,
): string | null {
  switch (grant) {
    case "mail":
      return settings?.send.mail ?? null;
    case "calendar":
      return "The agent can read and change the events in your calendar.";
    case "files":
      return (
        "The agent can find and read your files, and add new files, but " +
        "never changes or deletes a file."
      );
  }
}

/**
 * lexe.bot's privacy policy, which the step before a sign-in links to, as
 * does the sign-up form.
 */
export const PRIVACY_POLICY = "https://lexe.bot/privacy";

/** lexe.bot's terms, which the sign-up form links to. */
export const TERMS = "https://lexe.bot/terms";

/**
 * The step before a sign-in at `provider`, as Google asks before its
 * consent screen: a row per grant in `grants`, which the user ticks where
 * there is a choice, then what every connection gives and who gets it.
 * `again`, the address of the connection it connects again, asks for its
 * grants alone.
 */
export type ConnectStep = {
  kind: "provider";
  provider: ConnectionProvider;
  grants: Grant[];
  again: string | null;
  /** The id of the button that opened it, which Cancel focuses. */
  opener: string;
};

/** Whether `step` lets the user choose among its grants. */
export function chooses(step: ConnectStep): boolean {
  return !step.again && step.grants.length > 1;
}

/** The heading of the choices that connect a new account. */
export const NEW_ACCOUNT = "Connect a new account";

/** A step's heading, in the new account's heading's place. */
export function stepTitle({ provider, again }: ConnectStep): string {
  if (again) return `Connect ${again} again`;
  return `Connect a ${providerName(provider)} account`;
}

/**
 * What a step's box says above its grants: nothing above a lone grant that
 * the user can't untick, whose row says it all.
 */
export function grantsPrompt(step: ConnectStep): string | null {
  if (chooses(step)) return "What can your agent use?";
  return step.grants.length > 1 ? "What your agent can use" : null;
}

/**
 * A line of what the step says of every connection, `bold` between `before`
 * and `after`.
 */
export type Disclosed = { before: string; bold: string; after: string };

/**
 * What the step says of every connection. Only a cloud home connects, and
 * its model is Tinfoil's, behind its host's checker.
 */
export const DISCLOSED: Disclosed[] = [
  {
    before: "",
    bold: "Only your agent can use this access.",
    after: " Lexe can't.",
  },
  {
    before:
      "What the agent reads goes to the AI model, in a hardware enclave at " +
      "Tinfoil. ",
    bold: "Neither Tinfoil nor Lexe can read it.",
    after: "",
  },
  {
    before: "",
    bold: "Never used for ads or to train a model.",
    after: " Disconnect any time in Settings.",
  },
];

/**
 * What `home` can connect, or why it can't, as a sentence; null while the
 * core doesn't know. A provider this version doesn't know can't be asked for.
 */
export function connectable(
  home: HomeView | undefined,
): ConnectableView | null {
  const can = home?.connect.can;
  if (!can) return null;
  if (can.kind === "unavailable") return { ...can, why: sentence(can.why) };
  const providers = can.providers.filter((p) => p.provider !== "unknown");
  return { kind: "ready", providers };
}

/**
 * Whether Settings has anything to say of a home's connections: not of one
 * without any that never said what it can connect, as before it is paired.
 */
export function showsConnections(home: HomeView): boolean {
  const { connect } = home;
  const kept = home.connections.length || home.connectors.length;
  return !!(kept || connect.flow || connect.can);
}

/**
 * How a home's flow shows: under way, open at the provider or service with
 * the link to its sign-in, or the choices that start one, under a line on
 * how the last ended.
 */
export type FlowPanel =
  | { kind: "busy"; line: string }
  | { kind: "open"; line: string; link: Secret }
  | { kind: "choices"; line: string | null };

/** The panel of `flow`, the flow this device runs on a home, if any. */
export function flowPanel(flow: ConnectFlowView | null): FlowPanel {
  if (!flow) return { kind: "choices", line: null };
  const at = flow.connector ?? providerName(flow.provider);
  const { state } = flow;
  switch (state.kind) {
    case "starting":
    case "completing": {
      const line = flow.pasted ? "Connecting…" : "Opening the sign-in…";
      return { kind: "busy", line };
    }
    case "open":
      return {
        kind: "open",
        line: `Finish signing in at ${at}.`,
        link: state.link,
      };
    case "expired":
      return {
        kind: "choices",
        line:
          `The sign-in at ${at} took too long. Choose ${at} again to ` +
          "start over.",
      };
    case "failed":
      return { kind: "choices", line: sentence(state.error.message) };
    case "rejected":
      return {
        kind: "choices",
        line: sentence(state.why ?? `${at} refused the sign-in`),
      };
    // Its connection shows instead, so a connected flow says nothing.
    case "connected":
      return { kind: "choices", line: null };
  }
}

/** What a connection grants: "Mail", "Mail and calendar", "Files"… */
export function grantsWords(grants: readonly Grant[]): string {
  const said = listed(GRANTS.filter((grant) => grants.includes(grant)));
  return said.charAt(0).toUpperCase() + said.slice(1);
}

/** The grants, in the order a list of them names them. */
const GRANTS: readonly Grant[] = ["mail", "calendar", "files"];

/** A connection's icon: its first grant's, in the order lists name them. */
export function grantsIcon(grants: readonly Grant[]) {
  const first = GRANTS.find((grant) => grants.includes(grant)) ?? "mail";
  return OFFERS[first].icon;
}

/** A grant's name at `provider`, which names its drive for files. */
export function grantLabel(provider: ConnectionProvider, grant: Grant) {
  if (grant !== "files") return grantsWords([grant]);
  if (provider === "google") return "Drive";
  return provider === "microsoft" ? "OneDrive" : "Files";
}

/** What `provider` can connect, as its row says: `Mail, calendar, Drive`. */
export function grantsLine(
  provider: ConnectionProvider,
  grants: readonly Grant[],
): string {
  return GRANTS.filter((grant) => grants.includes(grant))
    .map((grant, i) => {
      const label = grantLabel(provider, grant);
      return i && grant !== "files" ? label.toLowerCase() : label;
    })
    .join(", ");
}

/**
 * What a provider's step asks for until the user ticks there: its one
 * grant, else all but files, which the user ticks to let the agent in their
 * drive.
 */
export function firstAsked(grants: readonly Grant[]): Grant[] {
  if (grants.length === 1) return [...grants];
  return grants.filter((grant) => grant !== "files");
}

/** A connection's line under its address: `Google · Mail and calendar`. */
export function connectionSummary({
  provider,
  grants,
}: ConnectionView): string {
  return `${providerName(provider)} · ${grantsWords(grants)}`;
}

/**
 * What a connection's state says: why it broke, that it went, and where to
 * take lexe.bot's access away when the home couldn't.
 */
export type ConnectionLine = {
  line: string;
  revoke: { href: string; label: string } | null;
};

/** The line of `connection`'s state, none while it works. */
export function connectionLine({
  provider,
  revoke_at,
  state,
}: ConnectionView): ConnectionLine | null {
  const at = providerName(provider);
  switch (state.kind) {
    case "connected":
      return null;
    case "broken":
      return { line: sentence(state.why), revoke: null };
    case "disconnected": {
      if (state.revoked) return { line: "Disconnected", revoke: null };
      const stillListed = `${at} may still list lexe.bot`;
      const line = `lexe.bot no longer has access, but ${stillListed}`;
      if (!revoke_at) return { line: `${line}.`, revoke: null };
      const revoke = { href: revoke_at, label: `Remove lexe.bot at ${at}` };
      return { line: `${line}:`, revoke };
    }
    case "unknown":
      return { line: "Update lexe.bot to see this connection.", revoke: null };
  }
}

/**
 * Whether `home` may be asked now to connect at `provider`: it connects
 * there, and runs no flow, or its flow ended.
 */
export function canConnect(
  home: HomeView,
  provider: ConnectionProvider,
): boolean {
  const can = connectable(home);
  return (
    flowPanel(home.connect.flow).kind === "choices" &&
    can?.kind === "ready" &&
    can.providers.some((p) => p.provider === provider)
  );
}

/**
 * What Disconnect asks first: what it takes away, and the other homes that
 * lose the same account.
 */
export function disconnectDialog({
  address,
  also_on,
  provider,
}: ConnectionView): ConfirmOptions {
  const at = providerName(provider);
  const lost =
    "Chats and routines can't use the account until you connect the " +
    "account again.";
  // Microsoft has no way for an app to take its own access away.
  const body = [
    provider === "microsoft"
      ? `lexe.bot loses access to ${address}. ${lost} ${at} lists lexe.bot ` +
        `until you remove lexe.bot at ${at}.`
      : `lexe.bot loses access to ${address} at ${at}. ${lost}`,
  ];
  if (also_on.length) {
    const loses = also_on.length === 1 ? "loses" : "lose";
    body.push(
      `${at} ends access for the whole account, so ${listed(also_on)} ` +
        `${loses} access too.`,
    );
  }
  return {
    title: `Disconnect ${address}?`,
    body: body.join(" "),
    confirmLabel: "Disconnect",
  };
}
