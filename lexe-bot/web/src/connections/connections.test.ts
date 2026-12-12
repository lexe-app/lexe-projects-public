import { describe, expect, it } from "vitest";
import type {
  ConnectableProvider,
  ConnectableView,
  ConnectFlowView,
  ConnectionState,
  ConnectionView,
  ConnectState,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import {
  canConnect,
  connectable,
  connectionLine,
  connectionSummary,
  disclosure,
  disconnectDialog,
  firstAsked,
  flowPanel,
  grantLabel,
  grantsIcon,
  grantsWords,
} from "./connections";

/** What a home connects at Microsoft. */
const MICROSOFT: ConnectableProvider = {
  provider: "microsoft",
  grants: ["mail", "calendar"],
};

const home = (can: HomeView["connect"]["can"]) =>
  ({ kind: "cloud", connect: { can, flow: null } }) as HomeView;

const flow = (state: ConnectState): ConnectFlowView => ({
  provider: "google",
  grants: ["mail"],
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
    const open = { kind: "open", link: "secret", expires_at: 0 } as const;
    expect(flowPanel({ ...flow(open), provider: "microsoft" })).toEqual({
      kind: "open",
      line: "Finish signing in at Microsoft.",
      link: "secret",
    });
  });

  it("says how a flow ended, over the choices again", () => {
    const line = (state: ConnectState) => {
      const panel = flowPanel(flow(state));
      return panel.kind === "choices" && panel.line;
    };
    expect(line({ kind: "expired" })).toBe("The sign-in expired.");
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
      line: "Disconnected here. Microsoft may still list lexe.bot:",
      revoke: {
        href: "https://account.live.com/consent/Manage",
        label: "Remove it at Microsoft",
      },
    });
    expect(connectionLine({ ...microsoft, revoke_at: null })).toEqual({
      line: "Disconnected here. Microsoft may still list lexe.bot.",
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
  const WHY_AND_WHO = [
    "The access goes to your cloud home, inside a confidential VM. Lexe's " +
      "servers keep it only sealed and can't use it.",
    "To answer you, the agent passes what it reads to the AI model, which " +
      "runs in a hardware enclave at Tinfoil. Neither Tinfoil nor Lexe can " +
      "read it.",
    "Nothing you connect is used for ads or to train a model. You can " +
      "disconnect in Settings at any time.",
  ];

  it("says what one grant gives, then who gets it", () => {
    expect(disclosure("google", ["calendar"])).toEqual({
      title: "Before you continue to Google",
      lines: [
        "The agent can read your calendar and change its events.",
        ...WHY_AND_WHO,
      ],
    });
  });

  it("says what each of several gives, in the order lists name them", () => {
    const { title, lines } = disclosure("microsoft", ["files", "mail"]);
    expect(title).toBe("Before you continue to Microsoft");
    expect(lines).toEqual([
      "The agent can read your mail and write drafts, and always asks " +
        "before it sends one.",
      "The agent can find and read your files, and add new ones. It never " +
        "changes or deletes one.",
      ...WHY_AND_WHO,
    ]);
  });
});

describe("the form's boxes at a provider", () => {
  it("name its drive for files", () => {
    expect(grantLabel("google", "files")).toBe("Drive");
    expect(grantLabel("microsoft", "files")).toBe("OneDrive");
    expect(grantLabel("dropbox", "files")).toBe("Files");
    expect(grantLabel("microsoft", "calendar")).toBe("Calendar");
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
        "lexe.bot's access to user@example.com is taken away at Google, and " +
        "chats that used it can't any more.",
      confirmLabel: "Disconnect",
    });
  });

  it("says that Microsoft keeps lexe.bot until the user removes it", () => {
    const microsoft = connection({ provider: "microsoft" });
    expect(disconnectDialog(microsoft).body).toBe(
      "lexe.bot forgets its access to user@example.com, and chats that used " +
        "it can't any more. Microsoft lists lexe.bot until you remove it " +
        "there.",
    );
  });

  it("names the other homes that lose the same account, and why", () => {
    const one = disconnectDialog(connection({ also_on: ["Work laptop"] }));
    expect(one.body).toContain(
      " Google ends access for the whole account, so Work laptop loses it " +
        "too.",
    );
    const two = connection({ also_on: ["Work laptop", "Home desktop"] });
    expect(disconnectDialog(two).body).toMatch(
      /so Work laptop and Home desktop lose it too\.$/,
    );
  });
});
