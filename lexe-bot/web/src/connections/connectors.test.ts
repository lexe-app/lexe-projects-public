import { describe, expect, it } from "vitest";
import type {
  ConnectorStateView,
  ConnectorToolView,
  ConnectorView,
  HomeView,
  ListedConnectorView,
} from "../../wasm/lexe_bot_wasm.js";
import { settingsWithAccountRows } from "../test/settings";
import {
  againStep,
  canConnectService,
  connectorLine,
  connectorSummary,
  listedStep,
  offerStep,
  removeDialog,
  serverLine,
  serviceDoes,
  services,
  serviceTitle,
  tokenAt,
  updateLine,
} from "./connectors";

const HEY: ListedConnectorView = {
  key: "hey",
  name: "HEY",
  host: "mcp.hey.com",
  run_by: "37signals",
  what: "mail, calendar and to-dos",
  token_at: null,
};
const TICKTICK: ListedConnectorView = {
  key: "ticktick",
  name: "TickTick",
  host: "mcp.ticktick.com",
  run_by: "TickTick",
  what: "tasks",
  token_at: "In the web app: Settings > Account > API Token",
};

const connector = (
  state: ConnectorStateView = { kind: "connected" },
  change: Partial<ConnectorView> = {},
): ConnectorView => ({
  id: "c1",
  name: "HEY",
  host: "mcp.hey.com",
  listed: "hey",
  service: HEY,
  state,
  tools: [],
  tool_groups: [],
  removing: false,
  ...change,
});

/** A cloud home that lists `listed` and keeps `connectors`. */
const home = (
  listed: ListedConnectorView[] | null,
  connectors: ConnectorView[] = [],
) =>
  ({
    kind: "cloud",
    connectors,
    connect: {
      can: { kind: "ready", providers: [] },
      flow: null,
      listed,
    },
  }) as unknown as HomeView;

describe("a connector in Settings", () => {
  it("says its host and how many tools it has", () => {
    expect(connectorSummary(connector())).toBe("mcp.hey.com");
    const tool: ConnectorToolView = {
      name: "list",
      title: null,
      kind: "reads",
      asks: false,
      always_allowed: false,
      always_asks: false,
    };
    const tools: ConnectorToolView[] = [
      tool,
      { ...tool, name: "add", kind: "writes" },
    ];
    expect(connectorSummary(connector(undefined, { tools }))).toBe(
      "mcp.hey.com · 2 tools",
    );
  });

  it("says why it needs a sign-in, that it went, or nothing", () => {
    expect(connectorLine(connector())).toBeNull();
    const why = "HEY refused its sign-in";
    expect(connectorLine(connector({ kind: "sign_in", why }))).toBe(`${why}.`);
    expect(connectorLine(connector({ kind: "removed", revoked: true }))).toBe(
      "Disconnected",
    );
    expect(connectorLine(connector({ kind: "removed", revoked: false }))).toBe(
      "lexe.bot no longer has access, but HEY may still list lexe.bot.",
    );
    expect(connectorLine(connector({ kind: "unknown" }))).toBe(
      "Update lexe.bot to see this connector.",
    );
  });

  it("asks before Disconnect, naming its server", () => {
    expect(removeDialog(connector())).toEqual({
      title: "Disconnect HEY?",
      body:
        "lexe.bot loses access to HEY at mcp.hey.com. Chats and routines " +
        "can't use HEY until you connect it again.",
      confirmLabel: "Disconnect",
    });
  });
});

describe("the services Settings offers", () => {
  it("are those listed with no connector kept", () => {
    expect(services(home([HEY, TICKTICK]))).toEqual([HEY, TICKTICK]);
    expect(services(home([HEY, TICKTICK], [connector()]))).toEqual([TICKTICK]);
    const removed = connector({ kind: "removed", revoked: true });
    expect(services(home([HEY], [removed]))).toEqual([HEY]);
  });

  it("are none from a home too old to list them, or that can't connect", () => {
    expect(services(home(null))).toBeNull();
    const why = "Only Cloud connects mail and calendar for now";
    const unavailable = home([HEY]);
    unavailable.connect.can = { kind: "unavailable", why };
    expect(services(unavailable)).toBeNull();
    expect(canConnectService(unavailable)).toBe(false);
  });

  it("wait while the home runs a flow", () => {
    const busy = home([HEY]);
    expect(canConnectService(busy)).toBe(true);
    busy.connect.flow = {
      provider: "unknown",
      grants: [],
      connector: "HEY",
      pasted: false,
      state: { kind: "starting" },
    };
    expect(canConnectService(busy)).toBe(false);
  });
});

describe("the step before connecting a service", () => {
  it("is headed by the service, and says where it runs", () => {
    const step = listedStep(HEY, "button");
    expect(step).toEqual({
      kind: "service",
      target: { kind: "listed", key: "hey" },
      about: {
        name: "HEY",
        host: "mcp.hey.com",
        run_by: "37signals",
        what: "mail, calendar and to-dos",
      },
      tokens: true,
      opener: "button",
    });
    expect(serviceTitle(step)).toBe("Connect HEY");
    if (step.kind !== "service") throw new Error("Not a service's step");
    expect(serverLine(step.about)).toBe("mcp.hey.com, run by 37signals");
  });

  it.each([
    ["ask", "ask", "It asks before a tool that changes anything."],
    ["ask", "auto", "It asks before a tool that changes anything."],
    [
      "auto",
      "ask",
      "It asks before using tools that may send to other people. " +
        "Your Settings let it go ahead without asking for other changes. " +
        "Some tools still ask every time.",
    ],
    [
      "auto",
      "auto",
      "Your Settings let it go ahead without asking, including when it " +
        "sends to other people. Some tools still ask every time.",
    ],
  ] as const)(
    "describes approvals with changes set to %s and sending set to %s",
    (mode, send, approval) => {
      const settings = settingsWithAccountRows([]);
      settings.mode = mode;
      settings.send.mode = send;
      const step = listedStep(HEY, "button");
      const shownHome = home([HEY]);
      expect(serviceDoes(step, shownHome, settings)).toBe(
        "The agent can reach your mail, calendar and to-dos through HEY's own " +
          `tools. ${approval}`,
      );
      const byAddress = { kind: "address", opener: "add" } as const;
      expect(serviceDoes(byAddress, shownHome, settings)).toBe(
        "The agent can use the server's own tools. It asks before each use " +
          "unless you've chosen Always allow for that tool.",
      );
    },
  );

  it("signs in to a connector again, by a token where its server takes one", () => {
    const why = "TickTick refused its sign-in";
    const ticktick = connector(
      { kind: "sign_in", why },
      { name: "TickTick", listed: "ticktick", service: TICKTICK },
    );
    const step = againStep(ticktick, "again");
    expect(serviceTitle(step)).toBe("Sign in to TickTick again");
    if (step.kind !== "service") throw new Error("Not a service's step");
    expect(step.target).toEqual({ kind: "again", connector: "c1" });
    expect(tokenAt(step, home([], [ticktick]))).toBe(TICKTICK.token_at);

    // One added by its address may take a token, whatever its server is.
    const added = connector(undefined, {
      name: "Docs",
      host: "mcp.example.com",
      listed: null,
      service: null,
    });
    const addedStep = againStep(added, "again");
    if (addedStep.kind !== "service") throw new Error("Not a service's step");
    expect(addedStep.about).toEqual({
      name: "Docs",
      host: "mcp.example.com",
      run_by: null,
      what: null,
    });
    expect(tokenAt(addedStep, home([], [added]))).toBe("");
    expect(serverLine(addedStep.about)).toBe("mcp.example.com");
    expect(
      serviceDoes(addedStep, home([], [added]), settingsWithAccountRows([])),
    ).toBe(
      "The agent can use the server's own tools. It asks before each use " +
        "unless you've chosen Always allow for that tool.",
    );
  });

  it("asks for a server's address", () => {
    const step = { kind: "address", opener: "add" } as const;
    expect(serviceTitle(step)).toBe("Add a service by its address");
  });
});

describe("where a step's token is made", () => {
  it("is as its home says when the step shows", () => {
    const step = listedStep(TICKTICK, "button");
    expect(tokenAt(step, home([TICKTICK]))).toBe(TICKTICK.token_at);
    const none = { ...TICKTICK, token_at: null };
    expect(tokenAt(step, home([none]))).toBeNull();
    expect(tokenAt(step, home(null))).toBeNull();
  });

  it("is nowhere for a connector gone, or an agent's offer", () => {
    const ticktick = connector(undefined, {
      listed: "ticktick",
      service: TICKTICK,
    });
    expect(tokenAt(againStep(ticktick, "again"), home([]))).toBeNull();
    const offer = {
      kind: "connector_offer",
      name: "TickTick",
      host: "mcp.ticktick.com",
      run_by: "TickTick",
      what: "tasks",
      target: { kind: "listed", key: "ticktick" },
    } as unknown as Parameters<typeof offerStep>[0];
    expect(tokenAt(offerStep(offer, "offer"), home([TICKTICK]))).toBeNull();
  });

  it("may be anywhere for a server added by its address", () => {
    const step = { kind: "address", opener: "add" } as const;
    expect(tokenAt(step, home(null))).toBe("");
  });
});

describe("a home too old to list services", () => {
  const machine = (listed: ListedConnectorView[] | null) =>
    ({ ...home(listed), kind: "machine", name: "Laptop" }) as HomeView;

  it("asks for lexebot updated on a person's own computer", () => {
    expect(updateLine(machine(null))).toBe(
      "Update lexebot on Laptop to connect more services.",
    );
    expect(updateLine(machine([HEY]))).toBeNull();
  });

  it("says nothing on Cloud, or before the home says what it connects", () => {
    expect(updateLine(home(null))).toBeNull();
    const unknown = machine(null);
    unknown.connect.can = null;
    expect(updateLine(unknown)).toBeNull();
  });
});
