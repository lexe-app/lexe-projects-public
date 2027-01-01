/**
 * Services' own tools, connected to a home as its connectors: what
 * Settings says of each, and the step before connecting one, from Settings
 * or the agent's offer.
 */

import type {
  BlockContent,
  ConnectorView,
  ConnectTarget,
  ErrorView,
  HomeView,
  ListedConnectorView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { plural, sentence } from "../lib/format";
import type { ConfirmOptions } from "../ui/confirm";
import { type ConnectStep, connectable, flowPanel } from "./connections";

/** The agent's offer to connect a service, or to sign in to one again. */
export type ConnectorOffer = Extract<BlockContent, { kind: "connector_offer" }>;

/**
 * What the step before connecting a service says of it: each of `host`,
 * `run_by` and `what` `null` where its home doesn't say.
 */
export type ServiceAbout = {
  name: string;
  host: string | null;
  run_by: string | null;
  what: string | null;
};

/**
 * The step before connecting `target`, as `about` says, or a server by the
 * address that the step asks for. Its button starts the home's flow.
 */
export type ServiceStep =
  | {
      kind: "service";
      target: ConnectTarget;
      about: ServiceAbout;
      /** Whether it may take a pasted token, where its server does. */
      tokens: boolean;
      /** The id of the button that opened it, which Cancel focuses. */
      opener: string;
      typed?: Typed;
    }
  | { kind: "address"; opener: string; typed?: Typed };

/**
 * What the user typed in a service's step, which it opens with: a server's
 * address and name, and the API token, once they chose to paste one.
 */
export type Typed = { url: string; name: string; token: string | null };

/**
 * The step before a sign-in, a provider's or a service's, with why the core
 * refused it, once sent.
 */
export type Step = (ConnectStep | ServiceStep) & { refused?: ErrorView };

/** What `step` opens with typed: nothing, unless the core refused it. */
export function typedIn(step: Step | null): Typed {
  const typed = step?.kind === "provider" ? undefined : step?.typed;
  return typed ?? { url: "", name: "", token: null };
}

/** The step before connecting the listed `service`. */
export function listedStep(
  service: ListedConnectorView,
  opener: string,
): ServiceStep {
  const { key, name, host, run_by, what } = service;
  const about = { name, host, run_by, what };
  const target = { kind: "listed", key } as const;
  return { kind: "service", target, about, tokens: true, opener };
}

/** The step before signing in to `connector` again. */
export function againStep(
  connector: ConnectorView,
  opener: string,
): Extract<ServiceStep, { kind: "service" }> {
  const { id, name, host, service } = connector;
  const about = {
    name,
    host,
    run_by: service?.run_by ?? null,
    what: service?.what ?? null,
  };
  const target = { kind: "again", connector: id } as const;
  return { kind: "service", target, about, tokens: true, opener };
}

/** The step that asks how to name another account at this service. */
export function anotherStep(
  connector: ConnectorView,
  opener: string,
): ServiceStep {
  return {
    ...againStep(connector, opener),
    target: { kind: "another", connector: connector.id, name: "" },
  };
}

/** A Settings step still needs the name. An offer already has one. */
export function asksAccountName(step: ServiceStep): boolean {
  return (
    step.kind === "service" &&
    step.target.kind === "another" &&
    !step.target.name
  );
}

/** The step before connecting what `offer` names, by its sign-in alone. */
export function offerStep(offer: ConnectorOffer, opener: string): ServiceStep {
  const { name, host, run_by, what, target } = offer;
  const about = { name, host, run_by, what };
  return { kind: "service", target, about, tokens: false, opener };
}

function targetConnector(target: ConnectTarget, home: HomeView | undefined) {
  if (target.kind !== "again" && target.kind !== "another") return undefined;
  return home?.connectors.find((c) => c.id === target.connector);
}

/**
 * Where the user makes an API token that `step`'s server takes in place of
 * a sign-in, as `home` says now: `""` for a server that may take one, which
 * nobody says, and `null` where the step takes none. A connector the user
 * added by its address may take one, whatever its server is.
 */
export function tokenAt(
  step: ServiceStep,
  home: HomeView | undefined,
): string | null {
  if (step.kind === "address") return "";
  const { target } = step;
  if (!step.tokens || target.kind === "address") return null;
  if (target.kind === "listed") {
    const listed = home?.connect.listed ?? [];
    return listed.find((s) => s.key === target.key)?.token_at ?? null;
  }
  const connector = targetConnector(target, home);
  if (!connector) return null;
  return connector.listed ? (connector.service?.token_at ?? null) : "";
}

/** What connects `name` as `target`: `Connect HEY`, `Sign in to HEY again`. */
export function connectTitle(name: string, target: ConnectTarget): string {
  if (target.kind === "again") return `Sign in to ${name} again`;
  return `Connect ${name}`;
}

/** A step's heading. */
export function serviceTitle(step: ServiceStep): string {
  if (step.kind === "address") return "Add a service by its address";
  if (asksAccountName(step)) return "Add another account";
  return connectTitle(step.about.name, step.target);
}

/** What a listed service reaches, as its row says: `Mail, calendar and…`. */
export function reachLine({ what }: ListedConnectorView): string {
  return what.charAt(0).toUpperCase() + what.slice(1);
}

/** Where a service's server is, and who runs it. */
export function serverLine({ host, run_by }: ServiceAbout): string | null {
  if (host && run_by) return `${host}, run by ${run_by}`;
  return host ?? (run_by && `Run by ${run_by}`);
}

/**
 * What the step says the agent can do and when it asks.
 * Twin of `serviceDoes` in the app's `connectors.dart`.
 */
export function serviceDoes(
  step: ServiceStep,
  home: HomeView | undefined,
  settings: SettingsView | null,
): string {
  const connector =
    step.kind === "service" ? targetConnector(step.target, home) : undefined;
  if (
    step.kind === "address" ||
    step.target.kind === "address" ||
    connector?.listed === null
  ) {
    return (
      "The agent can use the server's own tools. It asks before each use " +
      "unless you've chosen Always allow for that tool."
    );
  }

  const { about, target } = step;
  const name = target.kind === "listed" ? about.name : connector?.service?.name;
  const tools = name ? `${name}'s own tools` : "the service's own tools";
  const reach = about.what
    ? `The agent can reach your ${about.what} through ${tools}.`
    : `The agent can use ${tools}.`;
  if (!settings) return reach;
  if (settings.mode === "ask") {
    return `${reach} It asks before a tool that changes anything.`;
  }
  if (settings.send.mode === "ask") {
    return (
      `${reach} It asks before using tools that may send to other people. ` +
      "Your Settings let it go ahead without asking for other changes. " +
      "Some tools still ask every time."
    );
  }
  return (
    `${reach} Your Settings let it go ahead without asking, including when it ` +
    "sends to other people. Some tools still ask every time."
  );
}

/**
 * Why `home` connects no services, where the user can do something about
 * it: lexebot on their own computer is too old to.
 */
export function updateLine(home: HomeView): string | null {
  const ready = connectable(home)?.kind === "ready";
  if (!ready || home.connect.listed || home.kind === "cloud") return null;
  return `Update lexebot on ${home.name} to connect more services.`;
}

/** A connector's line under its name: `mcp.hey.com · 12 tools`. */
export function connectorSummary({ host, tools }: ConnectorView): string {
  return tools.length ? `${host} · ${plural(tools.length, "tool")}` : host;
}

/** The line of `connector`'s state, none while it works. */
export function connectorLine({ name, state }: ConnectorView): string | null {
  switch (state.kind) {
    case "connected":
      return null;
    case "sign_in":
      return sentence(state.why);
    case "removed":
      if (state.revoked) return "Disconnected";
      return (
        `lexe.bot no longer has access, but ${name} may still list ` +
        "lexe.bot."
      );
    case "unknown":
      return "Update lexe.bot to see this connector.";
  }
}

/** What Disconnect asks first. */
export function removeDialog({ name, host }: ConnectorView): ConfirmOptions {
  return {
    title: `Disconnect ${name}?`,
    body:
      `lexe.bot loses access to ${name} at ${host}. Chats and routines ` +
      `can't use ${name} until you connect it again.`,
    confirmLabel: "Disconnect",
  };
}

/**
 * The services that Settings offers to connect on `home`: those it lists
 * with no connector kept; `null` while it can't connect any, as when it is
 * too old to.
 */
export function services(home: HomeView): ListedConnectorView[] | null {
  const { listed } = home.connect;
  if (connectable(home)?.kind !== "ready" || !listed) return null;
  const kept = home.connectors
    .filter((connector) => connector.state.kind !== "removed")
    .map((connector) => connector.listed);
  return listed.filter((service) => !kept.includes(service.key));
}

/** Whether `home` may be asked now to connect a service: it runs no flow. */
export function canConnectService(home: HomeView): boolean {
  const idle = flowPanel(home.connect.flow).kind === "choices";
  return idle && services(home) !== null;
}
