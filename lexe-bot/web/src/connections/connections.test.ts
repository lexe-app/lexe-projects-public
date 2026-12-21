import { describe, expect, it } from "vitest";
import type {
  ConnectableProvider,
  ConnectableView,
  ConnectFlowView,
  ConnectionState,
  ConnectionView,
  ConnectorView,
  ConnectState,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import {
  type ConnectStep,
  canConnect,
  chooses,
  connectable,
  connectionLine,
  connectionSummary,
  disconnectDialog,
  firstAsked,
  flowPanel,
  grantLabel,
  grantsIcon,
  grantsLine,
  grantsPrompt,
  grantsWords,
  showsConnections,
  stepTitle,
} from "./connections";

/** What a home connects at Microsoft. */
const MICROSOFT: ConnectableProvider = {
  provider: "microsoft",
  grants: ["mail", "calendar"],
};

const home = (can: HomeView["connect"]["can"]) =>
  ({
    kind: "cloud",
    connectors: [],
    connect: { can, flow: null, listed: null },
  }) as unknown as HomeView;

const flow = (state: ConnectState): ConnectFlowView => ({
  provider: "google",
  grants: ["mail"],
  connector: null,
  pasted: false,
  state,
});

describe("connectable", () => {
  it("knows nothing while the core doesn't", () => {
    expect(connectable(home(null))).toBeNull();
    expect(connectable(undefined)).toBeNull();
  });

  it("offers what the home said, but a provider this version can't ask", () => {
    const can: ConnectableView = {
      kind: "ready",
      providers: [MICROSOFT, { provider: "unknown", grants: [] }],
    };
    expect(connectable(home(can))).toEqual({
      kind: "ready",
      providers: [MICROSOFT],
    });
    const none: ConnectableView = { kind: "ready", providers: [] };
    expect(connectable(home(none))).toEqual(none);
    const why = "This home can't open its vault, so it connects nothing";
    const unavailable = { kind: "unavailable", why } as const;
    expect(connectable(home(unavailable))).toEqual({
      kind: "unavailable",
      why: `${why}.`,
    });
  });
});

describe("showsConnections", () => {
  it("leaves out a home that never said, unless it has one or a flow", () => {
    const silent = { ...home(null), connections: [] };
    expect(showsConnections(silent)).toBe(false);
    const ready: ConnectableView = { kind: "ready", providers: [] };
    expect(showsConnections({ ...home(ready), connections: [] })).toBe(true);
    const connections = [{} as ConnectionView];
    expect(showsConnections({ ...silent, connections })).toBe(true);
    const connectors = [{} as ConnectorView];
    expect(showsConnections({ ...silent, connectors })).toBe(true);
    const starting = flow({ kind: "starting" });
    const connect = { can: null, flow: starting, listed: null };
    expect(showsConnections({ ...silent, connect })).toBe(true);
  });
});

describe("flowPanel", () => {
  it("shows the choices while no flow runs, or once one connected", () => {
    const choices = { kind: "choices", line: null };
    expect(flowPanel(null)).toEqual(choices);
    expect(flowPanel(flow({ kind: "connected" }))).toEqual(choices);
  });

  it("is busy while the flow starts, then open at its provider", () => {
    const busy = { kind: "busy", line: "Opening the sign-in…" };
    expect(flowPanel(flow({ kind: "starting" }))).toEqual(busy);
    expect(flowPanel(flow({ kind: "completing" }))).toEqual(busy);
    // A pasted token needs no sign-in.
    const pasted = { ...flow({ kind: "starting" }), pasted: true };
    expect(flowPanel(pasted)).toEqual({ kind: "busy", line: "Connecting…" });
    const open = { kind: "open", link: "secret", expires_at: 0 } as const;
    expect(flowPanel({ ...flow(open), provider: "microsoft" })).toEqual({
      kind: "open",
      line: "Finish signing in at Microsoft.",
      link: "secret",
    });
    const hey: ConnectFlowView = {
      provider: "unknown",
      grants: [],
      connector: "HEY",
      pasted: false,
      state: open,
    };
    expect(flowPanel(hey)).toEqual({
      kind: "open",
      line: "Finish signing in at HEY.",
      link: "secret",
    });
  });

  it("says how a flow ended, over the choices again", () => {
    const line = (state: ConnectState) => {
      const panel = flowPanel(flow(state));
      return panel.kind === "choices" && panel.line;
    };
    expect(line({ kind: "expired" })).toBe(
      "The sign-in at Google took too long. Choose Google again to start over.",
    );
    const message = "You said no at Google, so nothing was connected";
    const error = { kind: "other", message };
    expect(line({ kind: "failed", error } as ConnectState)).toBe(`${message}.`);
    expect(line({ kind: "rejected", why: null })).toBe(
      "Google refused the sign-in.",
    );
    expect(line({ kind: "rejected", why: "Not this account" })).toBe(
      "Not this account.",
    );
    expect(line({ kind: "rejected", why: "Not this account!" })).toBe(
      "Not this account!",
    );
  });
});

const connection = (change: Partial<ConnectionView> = {}): ConnectionView => ({
  id: "c",
  provider: "google",
  address: "user@example.com",
  grants: ["mail", "calendar"],
  state: { kind: "connected" },
  also_on: [],
  revoke_at: "https://myaccount.google.com/connections",
  ...change,
});

describe("a connection, in Settings", () => {
  it("says its provider and what it grants", () => {
    expect(connectionSummary(connection())).toBe("Google · Mail and calendar");
    expect(grantsWords(["calendar"])).toBe("Calendar");
    expect(grantsWords(["mail"])).toBe("Mail");
    const dropbox = connection({ provider: "dropbox", grants: ["files"] });
    expect(connectionSummary(dropbox)).toBe("Dropbox · Files");
    expect(grantsWords(["files", "calendar", "mail"])).toBe(
      "Mail, calendar and files",
    );
  });

  it("shows its first grant's icon", () => {
    expect(grantsIcon(["calendar", "mail"])).toBe("mail");
    expect(grantsIcon(["files", "calendar"])).toBe("calendar");
    expect(grantsIcon(["files"])).toBe("folder");
  });

  it("says nothing more while connected", () => {
    expect(connectionLine(connection())).toBeNull();
  });

  it("says why it broke, as a sentence", () => {
    const broken: ConnectionState = {
      kind: "broken",
      why: "Microsoft refused its token",
    };
    expect(connectionLine(connection({ state: broken }))).toEqual({
      line: "Microsoft refused its token.",
      revoke: null,
    });
  });

  it("says it went, and where to finish what the home couldn't", () => {
    const gone = (revoked: boolean): ConnectionState => ({
      kind: "disconnected",
      revoked,
    });
    expect(connectionLine(connection({ state: gone(true) }))).toEqual({
      line: "Disconnected",
      revoke: null,
    });
    const microsoft = connection({
      provider: "microsoft",
      state: gone(false),
      revoke_at: "https://account.live.com/consent/Manage",
    });
    expect(connectionLine(microsoft)).toEqual({
      line:
        "lexe.bot no longer has access, but Microsoft may still list " +
        "lexe.bot:",
      revoke: {
        href: "https://account.live.com/consent/Manage",
        label: "Remove lexe.bot at Microsoft",
      },
    });
    expect(connectionLine({ ...microsoft, revoke_at: null })).toEqual({
      line:
        "lexe.bot no longer has access, but Microsoft may still list " +
        "lexe.bot.",
      revoke: null,
    });
  });

  it("asks for a newer lexe.bot to show a state it doesn't know", () => {
    const unknown = connection({ state: { kind: "unknown" } });
    expect(connectionLine(unknown)?.line).toBe(
      "Update lexe.bot to see this connection.",
    );
  });

  it("can connect again where the home offers its provider", () => {
    expect(canConnect(home(null), "google")).toBe(false);
    const ready: ConnectableView = { kind: "ready", providers: [MICROSOFT] };
    expect(canConnect(home(ready), "microsoft")).toBe(true);
    const why = "No vault";
    expect(canConnect(home({ kind: "unavailable", why }), "google")).toBe(
      false,
    );

    // Not while a flow runs, and again once it ended.
    const flowing = (state: ConnectState) => {
      const base = home(ready);
      return { ...base, connect: { ...base.connect, flow: flow(state) } };
    };
    expect(canConnect(flowing({ kind: "starting" }), "microsoft")).toBe(false);
    expect(canConnect(flowing({ kind: "expired" }), "microsoft")).toBe(true);
  });
});

describe("the step before a sign-in", () => {
  const step = (change: Partial<ConnectStep> = {}): ConnectStep => ({
    kind: "provider",
    provider: "google",
    grants: ["mail", "calendar", "files"],
    again: null,
    opener: "button",
    ...change,
  });

  it("is headed by the account it connects", () => {
    expect(stepTitle(step())).toBe("Connect a Google account");
    expect(stepTitle(step({ provider: "microsoft" }))).toBe(
      "Connect a Microsoft account",
    );
    expect(stepTitle(step({ again: "user@example.com" }))).toBe(
      "Connect user@example.com again",
    );
  });

  it("asks what the agent can use where there is a choice", () => {
    expect(chooses(step())).toBe(true);
    expect(grantsPrompt(step())).toBe("What can your agent use?");
  });

  it("says what it can use for an account again, and nothing over one grant", () => {
    const again = step({
      again: "user@example.com",
      grants: ["mail", "calendar"],
    });
    expect(chooses(again)).toBe(false);
    expect(grantsPrompt(again)).toBe("What your agent can use");

    for (const one of [
      step({ provider: "dropbox", grants: ["files"] }),
      step({ again: "user@example.com", grants: ["mail"] }),
    ]) {
      expect(chooses(one)).toBe(false);
      expect(grantsPrompt(one)).toBeNull();
    }
  });
});

describe("a provider's grants", () => {
  it("name its drive for files", () => {
    expect(grantLabel("google", "files")).toBe("Drive");
    expect(grantLabel("microsoft", "files")).toBe("OneDrive");
    expect(grantLabel("dropbox", "files")).toBe("Files");
    expect(grantLabel("microsoft", "calendar")).toBe("Calendar");
  });

  it("show in a provider's row, in the order lists name them", () => {
    expect(grantsLine("google", ["files", "mail", "calendar"])).toBe(
      "Mail, calendar, Drive",
    );
    expect(grantsLine("microsoft", ["mail", "calendar", "files"])).toBe(
      "Mail, calendar, OneDrive",
    );
    expect(grantsLine("dropbox", ["files"])).toBe("Files");
  });

  it("ask for all but files at first, or a provider's one grant", () => {
    expect(firstAsked(["mail", "calendar", "files"])).toEqual([
      "mail",
      "calendar",
    ]);
    expect(firstAsked(["files"])).toEqual(["files"]);
  });
});

describe("disconnectDialog", () => {
  it("says what a disconnect takes away", () => {
    expect(disconnectDialog(connection())).toEqual({
      title: "Disconnect user@example.com?",
      body:
        "lexe.bot loses access to user@example.com at Google. Chats and " +
        "routines can't use the account until you connect the account again.",
      confirmLabel: "Disconnect",
    });
  });

  it("says that Microsoft keeps lexe.bot until the user removes it", () => {
    const microsoft = connection({ provider: "microsoft" });
    expect(disconnectDialog(microsoft).body).toBe(
      "lexe.bot loses access to user@example.com. Chats and routines can't " +
        "use the account until you connect the account again. Microsoft " +
        "lists lexe.bot until you remove lexe.bot at Microsoft.",
    );
  });

  it("names the other homes that lose the same account, and why", () => {
    const one = disconnectDialog(connection({ also_on: ["Work laptop"] }));
    expect(one.body).toContain(
      " Google ends access for the whole account, so Work laptop loses " +
        "access too.",
    );
    const two = connection({ also_on: ["Work laptop", "Home desktop"] });
    expect(disconnectDialog(two).body).toMatch(
      /so Work laptop and Home desktop lose access too\.$/,
    );
  });
});
