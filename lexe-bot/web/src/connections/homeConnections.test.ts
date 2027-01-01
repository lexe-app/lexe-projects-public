// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Client,
  ConnectableView,
  ConnectionState,
  ConnectionView,
  ConnectorStateView,
  ConnectorView,
  HomeView,
  ListedConnectorView,
  SettingsView,
  Update,
} from "../../wasm/lexe_bot_wasm.js";
import { connect } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import { turns } from "../test/turns";
import { DISCLOSED } from "./connections";
import HomeConnections from "./HomeConnections.svelte";

const confirmDialog = vi.hoisted(() =>
  vi.fn(
    async (_: { title: string; body?: string; confirmLabel: string }) => true,
  ),
);
vi.mock("../ui/confirm", () => ({ confirmDialog }));

const sent: Record<string, unknown>[] = [];
/** Gives the page an update, as the core does. */
let update: (update: Update) => void = () => {};
connect({
  subscribe(apply: (update: Update) => void) {
    update = apply;
  },
  dispatch: (intent: Record<string, unknown>) => sent.push(intent),
} as unknown as Client);
// `signIn`'s tests cover the link, so here the browser blocks each tab.
beforeEach(() => {
  vi.spyOn(window, "open").mockReturnValue(null);
});
afterEach(() => {
  update({ kind: "homes", homes: [] });
  update({ kind: "settings", settings: null });
  sent.length = 0;
  confirmDialog.mockClear();
  vi.restoreAllMocks();
});

const connection = (state: ConnectionState = { kind: "connected" }) =>
  ({
    id: "conn",
    provider: "google",
    address: "user@example.com",
    grants: ["mail"],
    state,
    also_on: [],
    revoke_at: "https://myaccount.google.com/connections",
  }) as ConnectionView;

/** What a home connects at Google and Microsoft. */
const READY: ConnectableView = {
  kind: "ready",
  providers: [
    { provider: "google", grants: ["mail", "calendar", "files"] },
    { provider: "microsoft", grants: ["mail", "calendar", "files"] },
  ],
};
/** What a home connects there and at Dropbox. */
const WITH_DROPBOX: ConnectableView = {
  kind: "ready",
  providers: [...READY.providers, { provider: "dropbox", grants: ["files"] }],
};

/** The cloud home with `connections`, which can connect as `can` says. */
function cloud(
  connections: ConnectionView[] = [],
  can: HomeView["connect"]["can"] = READY,
): HomeView {
  return {
    id: "cloud",
    kind: "cloud",
    name: "Cloud",
    connections,
    connectors: [],
    connect: { can, flow: null, listed: null },
  } as unknown as HomeView;
}

function section(
  home: HomeView,
  place:
    | { kind: "offers" }
    | { kind: "connection" | "connector"; id: string } = home.connections[0]
    ? { kind: "connection", id: home.connections[0].id }
    : home.connectors[0]
      ? { kind: "connector", id: home.connectors[0].id }
      : { kind: "offers" },
) {
  // The steps read the home from the views, as the core gives them.
  update({ kind: "homes", homes: [home] } as Update);
  const page = render(HomeConnections, { home, place });
  const { target } = page;
  const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();
  const buttons = () => [...target.querySelectorAll("button")].map(words);
  /** The steps' heading. */
  const heading = () => words(target.querySelector("h5")!);
  /** The providers in the first step, by their Connect buttons' names. */
  const providers = () =>
    [...target.querySelectorAll("[aria-label^='Connect a']")].map((b) =>
      b.getAttribute("aria-label"),
    );
  /** Clicks `provider`'s Connect. */
  const open = (provider: string) => {
    const name = `Connect a ${provider} account`;
    target.querySelector<HTMLElement>(`[aria-label="${name}"]`)!.click();
    flushSync();
  };
  /**
   * The open step's box: its heading, if any, and each grant, ticked or
   * not, or null where the user has no choice.
   */
  const step = () => {
    const box = target.querySelector("fieldset");
    if (!box) return null;
    const grants = [...box.querySelectorAll(".grant")].map((row) => [
      words(row.querySelector(".name")!),
      row.querySelector("input")?.checked ?? null,
    ]);
    const legend = box.querySelector("legend");
    const prompt = legend && words(legend);
    return { prompt, grants: Object.fromEntries(grants) };
  };
  /** Clicks the step's tick for `label`. */
  const tick = (label: string) => {
    [...target.querySelectorAll("fieldset label")]
      .find((row) => words(row.querySelector(".name")!) === label)!
      .querySelector("input")!
      .click();
    flushSync();
  };
  /** Whether each button can be pressed. */
  const enabled = () =>
    [...target.querySelectorAll("button")].map((b) => !b.disabled);
  return { ...page, buttons, heading, providers, open, step, tick, enabled };
}

describe("a home's connections, in Settings", () => {
  it("changes grants only after the user edits the connection's choices", () => {
    const saved = connection();
    const { click, step, tick } = section(cloud([saved]));
    click("Change");
    expect(step()).toEqual({
      prompt: "What can your agent use?",
      grants: { Mail: true, Calendar: false, Drive: false },
    });
    tick("Drive");
    click("Agree and continue");
    expect(sent).toEqual([
      {
        kind: "connect",
        home: "cloud",
        provider: "google",
        grants: ["mail", "files"],
      },
    ]);
  });

  it("shows a connection and its grants, which Disconnect ends", async () => {
    const { lines, buttons, click } = section(cloud([connection()]));
    expect(lines()).toContain("user@example.com");
    expect(lines()).toContain("Google · Mail");
    expect(buttons()).toContain("Disconnect");

    click("Disconnect");
    await turns();
    expect(confirmDialog).toHaveBeenCalledWith(
      expect.objectContaining({ title: "Disconnect user@example.com?" }),
    );
    expect(sent).toEqual([
      { kind: "disconnect", home: "cloud", connection: "conn" },
    ]);
  });

  it("disconnects nothing unless the dialog says so", async () => {
    confirmDialog.mockResolvedValueOnce(false);
    const { click } = section(cloud([connection()]));
    click("Disconnect");
    await turns();
    expect(sent).toEqual([]);
  });

  it("says why one broke, with Connect again beside Disconnect", () => {
    const why = "Google refused its token";
    const broken: ConnectionView = {
      ...connection({ kind: "broken", why }),
      grants: ["mail", "calendar"],
    };
    const { lines, buttons, click } = section(cloud([broken]));
    expect(lines()).toContain(`${why}.`);
    expect(buttons().slice(0, 2)).toEqual(["Connect again", "Disconnect"]);
    click("Connect again");
    click("Agree and continue");
    expect(sent).toEqual([
      {
        kind: "connect",
        home: "cloud",
        provider: "google",
        grants: ["mail", "calendar"],
      },
    ]);
  });

  it("offers Connect again only where the home can connect", () => {
    const broken = connection({ kind: "broken", why: "Refused." });
    const why = "This home connects nothing.";
    const { buttons } = section(cloud([broken], { kind: "unavailable", why }));
    expect(buttons()).toEqual(["Disconnect"]);
  });

  it("says one went, and where to remove lexe.bot if the home couldn't", () => {
    const revoked = { kind: "disconnected", revoked: true } as const;
    expect(section(cloud([connection(revoked)])).lines()).toContain(
      "Disconnected",
    );
    document.body.replaceChildren();

    const kept = { kind: "disconnected", revoked: false } as const;
    const { lines, target, buttons } = section(cloud([connection(kept)]));
    expect(lines()).toContain(
      "lexe.bot no longer has access, but Google may still list lexe.bot: " +
        "Remove lexe.bot at Google",
    );
    const link = target.querySelector("a")!;
    expect(link.getAttribute("href")).toBe(
      "https://myaccount.google.com/connections",
    );
    expect(buttons()).not.toContain("Disconnect");
  });

  it("asks for a newer lexe.bot for a state it doesn't know", () => {
    const { lines, buttons } = section(
      cloud([connection({ kind: "unknown" })]),
    );
    expect(lines()).toContain("Update lexe.bot to see this connection.");
    expect(buttons()).not.toContain("Disconnect");
  });
});

describe("connecting from Settings", () => {
  it("lists each provider, with what it connects", () => {
    const { heading, lines, providers, step } = section(
      cloud([], WITH_DROPBOX),
    );
    expect(heading()).toBe("Connect a new account");
    expect(lines()).toEqual([
      "Google",
      "Mail, calendar, Drive",
      "Microsoft",
      "Mail, calendar, OneDrive",
      "Dropbox",
      "Files",
    ]);
    expect(providers()).toEqual([
      "Connect a Google account",
      "Connect a Microsoft account",
      "Connect a Dropbox account",
    ]);
    expect(step()).toBeNull();
  });

  it("opens a provider's step in the list's place, all but its drive ticked", () => {
    const { heading, buttons, providers, step, open, target } = section(
      cloud(),
    );
    open("Google");
    expect(heading()).toBe("Connect a Google account");
    expect(step()).toEqual({
      prompt: "What can your agent use?",
      grants: { Mail: true, Calendar: true, Drive: false },
    });
    const disclosed = target.querySelectorAll(".disclosed li");
    expect([...disclosed].map((line) => line.textContent)).toEqual(
      DISCLOSED.map(({ before, bold, after }) => before + bold + after),
    );
    expect(buttons()).toEqual(["Agree and continue", "Cancel"]);
    expect(providers()).toEqual([]);
    // Focus goes to the step, which its heading names.
    expect(document.activeElement).toBe(target.querySelector("section"));
    expect(sent).toEqual([]);
    expect(window.open).not.toHaveBeenCalled();
  });

  it("connects what is ticked, one at least", () => {
    const { open, tick, click, enabled, step } = section(cloud());
    open("Microsoft");
    tick("Calendar");
    click("Agree and continue");
    expect(window.open).toHaveBeenCalledExactlyOnceWith(
      "about:blank",
      "_blank",
    );
    expect(sent).toEqual([
      {
        kind: "connect",
        home: "cloud",
        provider: "microsoft",
        grants: ["mail"],
      },
    ]);

    // The step opens again as it was ticked.
    open("Microsoft");
    expect(step()?.grants).toEqual({
      Mail: true,
      Calendar: false,
      OneDrive: false,
    });
    tick("Mail");
    expect(enabled()).toEqual([false, true]);
    tick("Calendar");
    expect(enabled()).toEqual([true, true]);
  });

  it("asks for a drive once ticked, and Dropbox for files", () => {
    const { open, tick, click, step } = section(cloud([], WITH_DROPBOX));
    open("Google");
    tick("Mail");
    tick("Drive");
    click("Agree and continue");
    open("Microsoft");
    tick("OneDrive");
    click("Agree and continue");

    // One grant needs no tick, nor a heading.
    open("Dropbox");
    expect(step()).toEqual({ prompt: null, grants: { Files: null } });
    click("Agree and continue");
    expect(sent).toMatchObject([
      { provider: "google", grants: ["calendar", "files"] },
      { provider: "microsoft", grants: ["mail", "calendar", "files"] },
      { provider: "dropbox", grants: ["files"] },
    ]);
  });

  it("goes back on Cancel to the list, and keeps what was ticked", () => {
    const { open, tick, click, heading, providers, step } = section(cloud());
    open("Microsoft");
    tick("Calendar");
    click("Cancel");
    expect(heading()).toBe("Connect a new account");
    expect(providers()).toHaveLength(2);
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "Connect a Microsoft account",
    );

    open("Microsoft");
    expect(step()?.grants).toEqual({
      Mail: true,
      Calendar: false,
      OneDrive: false,
    });
    expect(sent).toEqual([]);
    expect(window.open).not.toHaveBeenCalled();
  });

  it("says nothing while the core doesn't know", () => {
    const laptop = { ...cloud([], null), kind: "machine" } as HomeView;
    for (const home of [cloud([], null), laptop]) {
      const { lines, buttons } = section(home);
      expect(lines()).toEqual([]);
      expect(buttons()).toEqual([]);
    }
  });

  it("shows an older home's mail and calendar alone, with no Drive", () => {
    const older: ConnectableView = {
      kind: "ready",
      providers: [{ provider: "google", grants: ["mail", "calendar"] }],
    };
    const { lines, open, step } = section(cloud([], older));
    expect(lines()).toEqual(["Google", "Mail, calendar"]);
    open("Google");
    expect(step()?.grants).toEqual({ Mail: true, Calendar: true });
  });

  it("shows why a home can't connect, and no steps", () => {
    const why = "This home can't open its vault, so it connects nothing";
    const home = cloud([connection()], { kind: "unavailable", why });
    const offers = section(home, { kind: "offers" });
    expect(offers.lines()).toContain(`${why}.`);
    expect(offers.text()).not.toContain("Connect a new account");
    expect(section(home).lines()).toContain("user@example.com");
  });

  it("says so when there is nothing to show or connect", () => {
    const { lines } = section(cloud([], { kind: "ready", providers: [] }));
    expect(lines()).toEqual(["Cloud can't connect mail, calendar or files."]);
  });

  it("asks for lexebot updated on a person's own computer to list services", () => {
    const laptop = { ...cloud(), kind: "machine", name: "Laptop" } as HomeView;
    expect(section(laptop).lines()).toContain(
      "Update lexebot on Laptop to connect more services.",
    );
    document.body.replaceChildren();
    // Nothing the user does updates Cloud's, so it says nothing.
    const { lines } = section(cloud());
    expect(lines().filter((line) => line?.startsWith("Update"))).toEqual([]);
  });

  it("needs no such line beside a connection", () => {
    const { lines } = section(
      cloud([connection()], { kind: "ready", providers: [] }),
    );
    expect(lines()).toEqual(["user@example.com", "Google · Mail"]);
  });

  it("opens Connect again for the connection’s grants and restores focus on Cancel", () => {
    const broken: ConnectionView = {
      ...connection({ kind: "broken", why: "Refused." }),
      provider: "microsoft",
      grants: ["calendar"],
    };
    const { heading, step, buttons, click, control } = section(cloud([broken]));
    click("Connect again");
    expect(heading()).toBe("Connect user@example.com again");
    expect(step()).toEqual({ prompt: null, grants: { Calendar: null } });
    expect(buttons()).toEqual([
      "Connect again",
      "Disconnect",
      "Agree and continue",
      "Cancel",
    ]);
    expect(sent).toEqual([]);

    click("Cancel");
    expect(document.activeElement).toBe(control("Connect again"));
    expect(buttons()).toEqual(["Connect again", "Disconnect"]);
    expect(sent).toEqual([]);
  });

  it("offers Connect again only while no flow runs", () => {
    const home = cloud([connection({ kind: "broken", why: "Refused." })]);
    home.connect.flow = {
      provider: "microsoft",
      grants: ["mail"],
      connector: null,
      pasted: false,
      state: { kind: "starting" },
    };
    expect(section(home).buttons()).toEqual(["Disconnect", "Cancel"]);
  });

  it("shows the home's flow in the steps' place, with Cancel", () => {
    const home = cloud();
    home.connect.flow = {
      provider: "google",
      grants: ["mail"],
      connector: null,
      pasted: false,
      state: { kind: "starting" },
    };
    const { lines, providers, step, buttons, click } = section(home);
    expect(lines()).toContain("Opening the sign-in…");
    expect(providers()).toEqual([]);
    expect(step()).toBeNull();
    expect(buttons()).toEqual(["Cancel"]);
    click("Cancel");
    expect(sent).toEqual([{ kind: "dismiss_connection", home: "cloud" }]);
  });

  /** The cloud home, whose last flow failed. */
  function failed(): HomeView {
    const home = cloud();
    const error = { kind: "other", message: "Google is down" } as const;
    home.connect.flow = {
      provider: "google",
      grants: ["mail"],
      connector: null,
      pasted: false,
      state: { kind: "failed", error },
    };
    return home;
  }

  it("says how the last flow ended as an error, heard once", () => {
    const { target } = section(failed());
    const said = target.querySelector(".error-text");
    expect(said?.textContent).toBe("Google is down.");
    // The panel's live region says it, with no alert to say it again.
    expect(said?.parentElement?.getAttribute("aria-live")).toBe("polite");
    expect(target.querySelector("[role=alert]")).toBeNull();
  });

  it("takes away how the last flow ended as a step opens", () => {
    const { open, step } = section(failed());
    expect(sent).toEqual([]);
    open("Google");
    expect(step()).not.toBeNull();
    expect(sent).toEqual([{ kind: "dismiss_connection", home: "cloud" }]);
  });

  it("focuses the flow's panel on Agree and continue", () => {
    const { open, click, target } = section(cloud());
    open("Google");
    click("Agree and continue");
    const status = target.querySelector("[aria-live]");
    expect(document.activeElement).toBe(status);
    // Empty until the flow starts, so its line is heard once, as the live
    // region's.
    expect(status?.textContent?.trim()).toBe("");
  });
});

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

/** The cloud home, listing HEY and TickTick, with `connectors`. */
function listing(connectors: ConnectorView[] = []): HomeView {
  const home = cloud([], { kind: "ready", providers: [] });
  home.connect.listed = [HEY, TICKTICK];
  return { ...home, connectors };
}

const hey = (state: ConnectorStateView = { kind: "connected" }) =>
  ({
    id: "c1",
    name: "HEY",
    host: "mcp.hey.com",
    listed: "hey",
    service: HEY,
    state,
    tools: [
      {
        name: "list_mail",
        title: "List the mail",
        kind: "reads",
        asks: false,
        always_allowed: false,
        always_asks: false,
      },
      {
        name: "add_todo",
        title: null,
        kind: "writes",
        asks: true,
        always_allowed: false,
        always_asks: false,
      },
    ],
    tool_groups: [
      { kind: "reads", heading: "Reads (1)" },
      { kind: "writes", heading: "Writes (1)" },
    ],
    removing: false,
  }) as ConnectorView;

function approvals(
  mode: SettingsView["mode"],
  send: SettingsView["send"]["mode"],
) {
  update({
    kind: "settings",
    settings: { mode, send: { mode: send } } as SettingsView,
  });
  flushSync();
}

function openToolGroup(target: HTMLElement, heading: string) {
  const summary = [
    ...target.querySelectorAll<HTMLElement>(".tools summary"),
  ].find((label) => label.textContent?.trim() === heading)!;
  summary.click();
  const group = summary.closest("details")!;
  expect(group.open).toBe(true);
  return group;
}

describe("a home's connectors, in Settings", () => {
  it("shows a connector and its tools, which Disconnect ends", async () => {
    const { lines, click, target } = section(listing([hey()]));
    expect(lines()).toContain("HEY");
    expect(lines()).toContain("mcp.hey.com · 2 tools");
    openToolGroup(target, "Reads (1)");
    openToolGroup(target, "Writes (1)");
    const tools = [...target.querySelectorAll(".tool")].map((tool) =>
      tool.textContent?.replace(/\s+/g, " ").trim(),
    );
    expect(tools).toEqual(["List the mail", "add_todo Asks first"]);

    click("Disconnect");
    await turns();
    expect(confirmDialog).toHaveBeenCalledWith(
      expect.objectContaining({ title: "Disconnect HEY?" }),
    );
    expect(sent).toEqual([
      { kind: "remove_connector", home: "cloud", connector: "c1" },
    ]);
  });

  it("shows a single known kind as a closed group", () => {
    const connector = hey();
    connector.tools = connector.tools.slice(0, 1);
    connector.tool_groups = connector.tool_groups.slice(0, 1);
    const { target } = section(listing([connector]));
    const groups = target.querySelectorAll<HTMLDetailsElement>(".tools");
    expect(groups).toHaveLength(1);
    expect(groups[0].open).toBe(false);
    const reads = openToolGroup(target, "Reads (1)");
    expect(reads.querySelector(".tool")?.textContent?.trim()).toBe(
      "List the mail",
    );
  });

  it("waits on a Disconnect, and shows one that went with no buttons", () => {
    const removing = { ...hey(), removing: true };
    const { control } = section(listing([removing]));
    expect((control("Disconnecting…") as HTMLButtonElement).disabled).toBe(
      true,
    );
    document.body.replaceChildren();

    const gone = hey({ kind: "removed", revoked: true });
    const { lines, buttons, target } = section(listing([gone]));
    expect(lines()).toContain("Disconnected");
    expect(buttons()).not.toContain("Disconnect");
    expect(target.querySelector(".tools")).toBeNull();
  });

  it("lists the services not connected, and a server by its address", () => {
    const { heading, lines, buttons } = section(listing([hey()]), {
      kind: "offers",
    });
    expect(heading()).toBe("Connect a new account");
    expect(lines()).toContain("TickTick");
    expect(lines()).toContain("Tasks");
    expect(lines()).not.toContain("Mail, calendar and to-dos");
    expect(lines()).toContain("Another service");
    expect(lines()).toContain("Paste the address of its MCP server");
    expect(buttons()).toEqual(["Connect", "Add"]);
  });

  it("names each row's connector for a screen reader", () => {
    const why = "HEY refused its sign-in";
    const { target } = section(listing([hey({ kind: "sign_in", why })]));
    const labels = [...target.querySelectorAll("li button")].map((b) =>
      b.getAttribute("aria-label"),
    );
    expect(labels).toEqual(["Sign in to HEY again", "Disconnect HEY"]);
  });

  it("says which tools are allowed always, each with Ask again", () => {
    const allowed = hey();
    allowed.tools[1].always_allowed = true;
    allowed.tools[1].asks = false;
    const { target, click } = section(listing([allowed]));
    openToolGroup(target, "Reads (1)");
    const writes = openToolGroup(target, "Writes (1)");
    const tools = [...target.querySelectorAll(".tool")].map((tool) =>
      tool.textContent?.replace(/\s+/g, " ").trim(),
    );
    expect(tools).toEqual([
      "List the mail",
      "add_todo Always allowed Ask again",
    ]);
    const again = target.querySelector(".tool button")!;
    expect(again.getAttribute("aria-label")).toBe("Ask again before add_todo");
    expect(writes.open).toBe(true);
    click("Ask again");
    expect(sent).toEqual([
      { kind: "ask_again", home: "cloud", connector: "c1", tool: "add_todo" },
    ]);
  });

  it("updates the open tool list as chat and send approvals change", () => {
    const connector = { ...hey(), service: null };
    connector.tools[1].always_asks = true;
    connector.tools.push({ ...connector.tools[1], name: "another_tool" });
    connector.tool_groups[1].heading = "Writes (2)";
    const { target, set } = section(listing([connector]));
    const details = openToolGroup(target, "Writes (2)");
    const labels = () =>
      [...details.querySelectorAll(".tool .asks")].map((label) =>
        label.textContent?.trim(),
      );
    const notes = () =>
      [...target.querySelectorAll(".tools-hint")].map((note) =>
        note.textContent?.replace(/\s+/g, " ").trim(),
      );

    const unavailable = "‘Always allow’ unavailable";
    const autoNote =
      "For new chat requests and routine runs, the agent can send " +
      "without asking if the tool supports it.";
    expect(labels()).toEqual([unavailable, unavailable]);
    expect(notes()).toEqual([]);

    approvals("ask", "auto");
    expect(labels()).toEqual([unavailable, unavailable]);
    expect(notes()).toEqual([
      "For new chat requests, the agent asks before sending. Routines set " +
        "to go ahead without asking can still send with eligible tools.",
    ]);

    approvals("auto", "auto");
    expect(labels()).toEqual([unavailable, unavailable]);
    expect(notes()).toEqual([autoNote]);

    const singleFlagged = {
      ...connector,
      tools: connector.tools.slice(0, 2),
      tool_groups: hey().tool_groups,
    };
    set({ home: listing([singleFlagged]) });
    expect(labels()).toEqual([unavailable]);
    expect(notes()).toEqual([autoNote]);

    approvals("auto", "ask");
    expect(labels()).toEqual(["Always asks first"]);
    expect(notes()).toEqual([]);
    expect(target.querySelector(".tools[open]")).toBe(details);
    expect(details.querySelector("button")).toBeNull();
    expect(sent).toEqual([]);
  });

  it("keeps the always-asks label for an address at a listed host", () => {
    const manual = { ...hey(), listed: null, service: null };
    manual.tools[1].always_asks = true;
    approvals("auto", "auto");
    const { target } = section(listing([manual]));
    const details = openToolGroup(target, "Writes (1)");
    expect(details.querySelector(".tool .asks")?.textContent?.trim()).toBe(
      "Always asks first",
    );
    expect(target.querySelector(".tools-hint")).toBeNull();
    expect(details.querySelector("button")).toBeNull();
  });

  it("connects a listed service by its sign-in, with a tab", () => {
    const { target, heading, lines, click } = section(listing());
    target.querySelector<HTMLElement>('[aria-label="Connect HEY"]')!.click();
    flushSync();
    expect(heading()).toBe("Connect HEY");
    expect(lines()).toContain("mcp.hey.com, run by 37signals");
    expect(target.querySelectorAll(".disclosed li")).toHaveLength(
      DISCLOSED.length,
    );
    // HEY takes no pasted token.
    expect(() => click("Use an API token instead")).toThrow();

    click("Agree and continue");
    expect(window.open).toHaveBeenCalledOnce();
    expect(sent).toEqual([
      {
        kind: "connect_connector",
        home: "cloud",
        target: { kind: "listed", key: "hey" },
        token: null,
      },
    ]);
  });

  it("copies only the exact open link", async () => {
    const home = listing();
    const link = "https://sign-in.invalid/?state=a%2bb%2F%3D&next=x+y&next=%26";
    home.connect.flow = {
      provider: "unknown",
      grants: [],
      connector: "TickTick",
      pasted: false,
      state: { kind: "open", link, expires_at: Date.now() / 1000 + 600 },
    };
    const write = vi
      .spyOn(navigator.clipboard, "writeText")
      .mockResolvedValue(undefined);
    const { target, click, text } = section(home);
    expect(text()).toContain("Paste only into your own browser.");
    expect(write.mock.calls.length).toBe(0);
    click("Copy sign-in link");
    expect(write.mock.calls.length).toBe(1);
    expect(write.mock.calls[0][0] === link).toBe(true);
    await vi.waitFor(() => expect(text()).toContain("Sign-in link copied."));
    expect(target.innerHTML.includes("a%2bb")).toBe(false);
    expect(window.open).not.toHaveBeenCalled();
    expect(sent).toEqual([]);
  });

  function openTickTick(target: HTMLElement) {
    target
      .querySelector<HTMLElement>('[aria-label="Connect TickTick"]')!
      .click();
    flushSync();
    return target.querySelector<HTMLInputElement>("input[type=checkbox]")!;
  }

  it("uses another browser for just one TickTick sign-in", () => {
    const { target, click } = section(listing());
    openTickTick(target).click();
    click("Cancel");
    const manual = openTickTick(target);
    expect(manual.checked).toBe(false);
    manual.click();
    expect(sent).toEqual([]);
    click("Agree and continue");
    expect(window.open).not.toHaveBeenCalled();
    expect(sent).toEqual([
      {
        kind: "connect_connector",
        home: "cloud",
        target: { kind: "listed", key: "ticktick" },
        token: null,
      },
    ]);
    expect(openTickTick(target).checked).toBe(false);
  });

  it("drops TickTick consent and typed tokens when the home changes", () => {
    const first = listing();
    const other = { ...listing(), id: "other" };
    const { click, target, set, fill } = section(first);
    update({ kind: "homes", homes: [first, other] });
    openTickTick(target).click();
    set({ home: other });
    expect(target.querySelector("form")).toBeNull();
    expect(openTickTick(target).checked).toBe(false);
    click("Use an API token instead");
    fill("input[type=password]", "synthetic");
    set({ home: first });
    expect(target.querySelector("form")).toBeNull();
    expect(openTickTick(target).checked).toBe(false);
    click("Use an API token instead");
    const field = target.querySelector<HTMLInputElement>(
      "input[type=password]",
    );
    expect(field?.value).toBe("");
    expect(sent).toEqual([]);
  });

  it("connects by a pasted token, once there is one, with no tab", () => {
    const { target, click, fill, control, lines } = section(listing());
    openTickTick(target);
    const manual = () =>
      target.querySelector<HTMLInputElement>("input[type=checkbox]");
    manual()!.click();
    click("Use an API token instead");
    expect(manual()).toBeNull();
    click("Sign in instead");
    expect(manual()?.checked).toBe(false);
    click("Use an API token instead");
    expect(lines()).toContain(TICKTICK.token_at);
    const agree = () => control("Agree and continue") as HTMLButtonElement;
    expect(agree().disabled).toBe(true);
    fill("input[type=password]", "tt-secret");
    expect(agree().disabled).toBe(false);

    click("Agree and continue");
    expect(window.open).not.toHaveBeenCalled();
    expect(sent).toEqual([
      {
        kind: "connect_connector",
        home: "cloud",
        target: { kind: "listed", key: "ticktick" },
        token: "tt-secret",
      },
    ]);
  });

  it("connects a server by its address, named by the user or its host", () => {
    const { click, fill, control, heading } = section(listing());
    click("Add");
    expect(heading()).toBe("Add a service by its address");
    const agree = () => control("Agree and continue") as HTMLButtonElement;
    expect(agree().disabled).toBe(true);
    fill("input[type=url]", " https://mcp.example.com/mcp ");
    click("Agree and continue");
    click("Add");
    fill("input[type=url]", "https://docs.example.com");
    fill("input[type=text]", " Docs ");
    click("Agree and continue");
    expect(sent).toMatchObject([
      {
        kind: "connect_connector",
        target: {
          kind: "address",
          url: "https://mcp.example.com/mcp",
          name: null,
        },
        token: null,
      },
      {
        target: {
          kind: "address",
          url: "https://docs.example.com",
          name: "Docs",
        },
      },
    ]);
  });

  it("signs in to a connector again, from its row", () => {
    const why = "HEY refused its sign-in";
    const { click, heading, lines } = section(
      listing([hey({ kind: "sign_in", why })]),
    );
    expect(lines()).toContain(`${why}.`);
    click("Sign in again");
    expect(heading()).toBe("Sign in to HEY again");
    click("Agree and continue");
    expect(sent).toEqual([
      {
        kind: "connect_connector",
        home: "cloud",
        target: { kind: "again", connector: "c1" },
        token: null,
      },
    ]);
  });

  it("focuses the token's field as it shows, and its button as it goes", () => {
    const { click, target, lines } = section(listing());
    click("Add");
    click("Use an API token instead");
    const field = target.querySelector("input[type=password]");
    expect(document.activeElement).toBe(field);
    expect(lines()).toContain(
      "Use this if the service gave you a token in place of a sign-in page.",
    );
    click("Sign in instead");
    expect(document.activeElement?.textContent?.trim()).toBe(
      "Use an API token instead",
    );
  });

  it("connects on Enter in a field", () => {
    const { click, fill, submit } = section(listing());
    click("Add");
    fill("input[type=url]", "https://mcp.example.com/mcp");
    submit();
    expect(sent).toMatchObject([
      { kind: "connect_connector", target: { kind: "address" } },
    ]);
  });

  it("sends an address with no scheme, for the core to answer", () => {
    const { click, fill, target } = section(listing());
    click("Add");
    expect(target.querySelector("form")?.noValidate).toBe(true);
    fill("input[type=url]", "mcp.example.com");
    click("Agree and continue");
    expect(sent).toMatchObject([
      { target: { kind: "address", url: "mcp.example.com" } },
    ]);
  });

  it("shows a refused address by its field, keeping what was typed", () => {
    const { click, fill, heading, target } = section(listing());
    const url = "https://me:secret@mcp.example.com/mcp";
    click("Add");
    fill("input[type=url]", url);
    fill("input[type=text]", "Docs");
    click("Use an API token instead");
    fill("input[type=password]", "tok");
    click("Agree and continue");
    const message = "Take the sign-in out of the address and use an API token";
    update({ kind: "error", error: { kind: "server_address", message } });
    flushSync();

    expect(heading()).toBe("Add a service by its address");
    const address = target.querySelector("input[type=url]")!;
    const said = [...target.querySelectorAll(".error-text")];
    expect(said.map((line) => line.textContent?.trim())).toEqual([
      `${message}.`,
    ]);
    expect(said[0].previousElementSibling).toBe(address);
    expect(address.getAttribute("aria-invalid")).toBe("true");
    const describedBy = address.getAttribute("aria-describedby")!.split(" ");
    expect(describedBy).toContain(said[0].id);
    const value = (selector: string) =>
      target.querySelector<HTMLInputElement>(selector)?.value;
    const fields = ["url", "text", "password"];
    expect(fields.map((type) => value(`input[type=${type}]`))).toEqual([
      url,
      "Docs",
      "tok",
    ]);
  });

  it("says any other refusal above the buttons", () => {
    const { click, fill, lines, target } = section(listing());
    click("Add");
    fill("input[type=url]", "https://mcp.example.com/mcp");
    click("Agree and continue");
    const message = "This home doesn't offer that service";
    update({ kind: "error", error: { kind: "other", message } });
    flushSync();

    expect(lines()).toContain(`${message}.`);
    const said = target.querySelector(".error-text")!;
    expect(said.nextElementSibling?.className).toContain("buttons");
    const address = target.querySelector("input[type=url]")!;
    expect(address.getAttribute("aria-invalid")).toBe("false");
  });

  it("sends no token typed for another service's step", () => {
    const why = "HEY refused its sign-in";
    const home = listing([hey({ kind: "sign_in", why })]);
    const { target, click, fill, heading, leave } = section(home, {
      kind: "offers",
    });
    const value = (selector: string) =>
      target.querySelector<HTMLInputElement>(selector)?.value;
    /** Types a token in TickTick's step, without sending it. */
    const typeTickTicks = () => {
      target
        .querySelector<HTMLElement>('[aria-label="Connect TickTick"]')!
        .click();
      flushSync();
      click("Use an API token instead");
      fill("input[type=password]", "tt-secret");
    };
    // A server's address's step, opened once TickTick's is cancelled, opens
    // empty too.
    typeTickTicks();
    click("Cancel");
    click("Add");
    expect(heading()).toBe("Add a service by its address");
    const fields = [value("input[type=url]"), value("input[type=text]")];
    expect(fields).toEqual(["", ""]);
    expect(target.querySelector("input[type=password]")).toBeNull();
    click("Use an API token instead");
    expect(value("input[type=password]")).toBe("");
    click("Sign in instead");
    fill("input[type=url]", "https://mcp.example.com/mcp");
    click("Agree and continue");

    // A detail for a saved service opens its own sign-in step.
    typeTickTicks();
    leave();
    const saved = section(home);
    saved.click("Sign in again");
    expect(saved.heading()).toBe("Sign in to HEY again");
    expect(saved.target.querySelector("input[type=password]")).toBeNull();
    saved.click("Agree and continue");

    expect(sent).toEqual([
      {
        kind: "connect_connector",
        home: "cloud",
        target: {
          kind: "address",
          url: "https://mcp.example.com/mcp",
          name: null,
        },
        token: null,
      },
      {
        kind: "connect_connector",
        home: "cloud",
        target: { kind: "again", connector: "c1" },
        token: null,
      },
    ]);
  });

  it("opens each step empty after a flow started", () => {
    const { click, fill, target } = section(listing());
    click("Add");
    fill("input[type=url]", "https://mcp.example.com/mcp");
    click("Use an API token instead");
    fill("input[type=password]", "tok");
    click("Agree and continue");
    // The token's flow connects at once, so the steps stay.
    const connected = listing();
    connected.connect.flow = {
      provider: "unknown",
      grants: [],
      connector: "mcp.example.com",
      pasted: true,
      state: { kind: "connected" },
    };
    update({ kind: "homes", homes: [connected] } as Update);
    flushSync();

    click("Add");
    const url = target.querySelector<HTMLInputElement>("input[type=url]");
    expect(url?.value).toBe("");
    expect(target.querySelector("input[type=password]")).toBeNull();
  });

  it("reads where a connector's token is made as its step shows", () => {
    const why = "TickTick refused its sign-in";
    const ticktick = {
      ...hey({ kind: "sign_in", why }),
      name: "TickTick",
      listed: "ticktick",
      service: { ...TICKTICK, token_at: null },
    };
    const { click, set, buttons, lines } = section(listing([ticktick]));
    click("Sign in again");
    expect(buttons()).not.toContain("Use an API token instead");
    const listed = listing([{ ...ticktick, service: TICKTICK }]);
    update({ kind: "homes", homes: [listed] } as Update);
    set({ home: listed });
    click("Use an API token instead");
    expect(lines()).toContain(TICKTICK.token_at);
  });

  it("says Connecting… while a pasted token's flow starts", () => {
    const home = listing();
    home.connect.flow = {
      provider: "unknown",
      grants: [],
      connector: "TickTick",
      pasted: true,
      state: { kind: "starting" },
    };
    expect(section(home).lines()).toContain("Connecting…");
  });
});
