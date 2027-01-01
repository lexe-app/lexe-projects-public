// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

vi.mock("../ui/confirm", () => ({ confirmDialog: async () => true }));

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });
const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();
/**
 * The first step: a row per provider and service, with what it connects,
 * and one that adds a server by its address.
 */
const LIST = {
  lines: [
    "Google",
    "Mail, calendar, Drive",
    "Microsoft",
    "Mail, calendar, OneDrive",
    "Dropbox",
    "Files",
    "HEY",
    "Mail, calendar and to-dos",
    "Fastmail",
    "Mail, calendar and contacts",
    "TickTick",
    "Tasks",
    "Another service",
    "Paste the address of its MCP server",
  ],
  buttons: [
    "Connect",
    "Connect",
    "Connect",
    "Connect",
    "Connect",
    "Connect",
    "Add",
  ],
};

let unmountSection = () => {};
afterEach(() => {
  unmountSection();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * The fake in `scenario`, and a home's connection controls, as
 * the home stands when `show` mounts it: its lines and buttons.
 */
async function start(scenario: FakeScenario) {
  vi.resetModules();
  // `signIn`'s tests cover the link, so here the browser blocks each tab.
  vi.spyOn(window, "open").mockReturnValue(null);
  const { views } = await startFake(scenario);
  // The section, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Section = (await import("./HomeConnections.svelte")).default;
  await until(() => expect(views.homes.length).toBeGreaterThan(0));

  const home = (name = "Cloud") => views.homes.find((h) => h.name === name)!;
  const target = document.body.appendChild(document.createElement("div"));
  const show = (name = "Cloud", connection?: string) => {
    unmountSection();
    const shown = mount(Section, {
      target,
      props: {
        home: home(name),
        place: connection
          ? { kind: "connection", id: connection }
          : { kind: "offers" },
      },
    });
    unmountSection = () => unmount(shown);
    flushSync();
    const all = (selector: string) =>
      [...target.querySelectorAll(selector)].map(words);
    return { lines: all("p"), buttons: all("button") };
  };
  const showConnection = () => show("Cloud", home().connections[0].id);
  const click = (name: string) => {
    [...target.querySelectorAll("button")]
      .find((b) => words(b) === name)!
      .click();
    flushSync();
  };
  /** Clicks `provider`'s Connect. */
  const open = (provider: string) => {
    const name = `Connect a ${provider} account`;
    target.querySelector<HTMLElement>(`[aria-label="${name}"]`)!.click();
    flushSync();
  };
  const untick = (grant: string) => {
    [...target.querySelectorAll("fieldset label")]
      .find((row) => words(row.querySelector(".name")!) === grant)!
      .querySelector("input")!
      .click();
    flushSync();
  };
  const flow = () => home().connect.flow?.state.kind;
  return { views, home, show, showConnection, click, open, untick, flow };
}

describe("a home's connections in Settings, on the fake", () => {
  it("connects mail at Google from the steps", {
    timeout: 30_000,
  }, async () => {
    const { home, show, showConnection, click, open, untick, flow } =
      await start("connections_none");
    expect(show()).toEqual(LIST);
    open("Google");
    untick("Calendar");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("open"));
    expect(show().lines).toContain("Finish signing in at Google.");
    await until(() => expect(home().connections).toHaveLength(1));
    expect(showConnection().lines.slice(0, 2)).toEqual([
      "user@example.com",
      "Google · Mail",
    ]);
  });

  it("connects files at Dropbox, which asks for nothing more", {
    timeout: 30_000,
  }, async () => {
    const { home, show, showConnection, click, open, flow } =
      await start("connections_none");
    show();
    open("Dropbox");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("open"));
    expect(show().lines).toContain("Finish signing in at Dropbox.");
    await until(() => expect(home().connections).toHaveLength(1));
    expect(showConnection().lines.slice(0, 2)).toEqual([
      "user@example.com",
      "Dropbox · Files",
    ]);
  });

  it("disconnects the user's mail, revoked at Google", {
    timeout: 30_000,
  }, async () => {
    const { home, showConnection, click } = await start("mail_connected");
    const { lines, buttons } = showConnection();
    expect(lines.slice(0, 2)).toEqual(["user@example.com", "Google · Mail"]);
    expect(buttons).toContain("Disconnect");
    click("Disconnect");
    await until(() =>
      expect(home().connections[0]?.state).toEqual({
        kind: "disconnected",
        revoked: true,
      }),
    );
    expect(showConnection().lines).toContain("Disconnected");
  });

  it("says why Google's broke, which Connect again repairs", {
    timeout: 30_000,
  }, async () => {
    const { home, showConnection, click, flow } =
      await start("connection_broken");
    expect(showConnection()).toEqual({
      lines: [
        "user@example.com",
        "Google · Mail and calendar",
        "Google no longer accepts lexe.bot's access to this account, so " +
          "connect the account again.",
      ],
      buttons: ["Connect again", "Disconnect"],
    });
    const { id } = home().connections[0];

    click("Connect again");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("open"));
    await until(() => expect(flow()).toBe("connected"));
    expect(home().connections).toMatchObject([
      { id, state: { kind: "connected" } },
    ]);
    expect(showConnection()).toEqual({
      lines: ["user@example.com", "Google · Mail and calendar"],
      buttons: ["Change", "Disconnect"],
    });
  });

  it("disconnects a broken connection, revoked at Google", {
    timeout: 30_000,
  }, async () => {
    const { home, showConnection, click } = await start("connection_broken");
    showConnection();
    click("Disconnect");
    await until(() =>
      expect(home().connections[0]?.state).toEqual({
        kind: "disconnected",
        revoked: true,
      }),
    );
    expect(showConnection().lines).toEqual([
      "user@example.com",
      "Google · Mail and calendar",
      "Disconnected",
    ]);
  });

  it("says where to remove lexe.bot once Microsoft's is disconnected", {
    timeout: 30_000,
  }, async () => {
    const { home, show, showConnection, click, open, flow } =
      await start("connections_none");
    show();
    open("Microsoft");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("connected"));

    // Microsoft revokes no single app's token.
    showConnection();
    click("Disconnect");
    await until(() =>
      expect(home().connections[0]?.state).toEqual({
        kind: "disconnected",
        revoked: false,
      }),
    );
    expect(showConnection().lines).toEqual([
      "user@outlook.com",
      "Microsoft · Mail and calendar",
      "lexe.bot no longer has access, but Microsoft may still list lexe.bot: " +
        "Remove lexe.bot at Microsoft",
    ]);
  });

  it("shows the home's open flow, which Cancel stops", {
    timeout: 30_000,
  }, async () => {
    const { show, click, flow } = await start("connection_flow_open");
    expect(show()).toMatchObject({
      lines: ["Finish signing in at Google."],
      buttons: ["Open the sign-in", "Copy sign-in link", "Cancel"],
    });
    click("Cancel");
    await until(() => expect(flow()).toBeUndefined());
    expect(show()).toEqual(LIST);
  });

  it("says why a home can't connect, with no steps", {
    timeout: 30_000,
  }, async () => {
    const { home, show } = await start("connections_unavailable");
    expect(home().connect.can?.kind).toBe("unavailable");
    expect(show()).toEqual({
      lines: ["Cloud couldn't open your connected accounts."],
      buttons: [],
    });
  });

  it("shows nothing connected while an offer waits", {
    timeout: 30_000,
  }, async () => {
    const { show } = await start("offer_waiting");
    expect(show()).toEqual(LIST);
  });

  it("says why a flow failed, with the list again", {
    timeout: 30_000,
  }, async () => {
    const { show, click, open, flow } = await start("connection_fails");
    show();
    open("Microsoft");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("failed"));
    expect(show()).toEqual({
      lines: [
        "You said no at Microsoft, so nothing was connected.",
        ...LIST.lines,
      ],
      buttons: LIST.buttons,
    });
  });

  it("says a sign-in expired, with the list again", {
    timeout: 30_000,
  }, async () => {
    const { show, click, open, flow } = await start("connection_expires");
    show();
    open("Google");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("expired"));
    expect(show()).toEqual({
      lines: [
        "The sign-in at Google took too long. Choose Google again to start " +
          "over.",
        ...LIST.lines,
      ],
      buttons: LIST.buttons,
    });
  });

  it("says nothing on a machine home that hasn't said", {
    timeout: 30_000,
  }, async () => {
    const { home, show } = await start("connections_none");
    expect(home("Work laptop").connect.can).toBeNull();
    expect(show("Work laptop")).toEqual({ lines: [], buttons: [] });
  });

  it("says why a paired machine home can't connect", {
    timeout: 30_000,
  }, async () => {
    const { show } = await start("sandbox_in_force");
    expect(show("Work laptop")).toEqual({
      lines: ["Only Cloud connects mail and calendar for now."],
      buttons: [],
    });
  });
});
