// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Client,
  ConnectableView,
  ConnectionState,
  ConnectionView,
  HomeView,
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
connect({
  subscribe() {},
  dispatch: (intent: Record<string, unknown>) => sent.push(intent),
} as unknown as Client);
// `signIn`'s tests cover the link, so here the browser blocks each tab.
beforeEach(() => {
  vi.spyOn(window, "open").mockReturnValue(null);
});
afterEach(() => {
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
    name: "Cloud",
    connections,
    connect: { can, flow: null },
  } as unknown as HomeView;
}

function section(home: HomeView) {
  const page = render(HomeConnections, { home });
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
    const { lines, text } = section(
      cloud([connection()], { kind: "unavailable", why }),
    );
    expect(lines()).toContain(`${why}.`);
    expect(text()).not.toContain("Connect a new account");
    // Its connections show all the same.
    expect(lines()).toContain("user@example.com");
  });

  it("says so when there is nothing to show or connect", () => {
    const { lines, text } = section(
      cloud([], { kind: "ready", providers: [] }),
    );
    expect(text()).toMatch(/^Connections/);
    expect(lines()).toEqual(["Cloud can't connect mail, calendar or files."]);
  });

  it("needs no such line beside a connection", () => {
    const { lines } = section(
      cloud([connection()], { kind: "ready", providers: [] }),
    );
    expect(lines()).toEqual(["user@example.com", "Google · Mail"]);
  });

  it("opens Connect again's step in the list's place, of the connection's grants", () => {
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
    expect(heading()).toBe("Connect a new account");
    expect(buttons()).toEqual([
      "Connect again",
      "Disconnect",
      "Connect",
      "Connect",
    ]);
    expect(sent).toEqual([]);
  });

  it("offers Connect again only while no flow runs", () => {
    const home = cloud([connection({ kind: "broken", why: "Refused." })]);
    home.connect.flow = {
      provider: "microsoft",
      grants: ["mail"],
      state: { kind: "starting" },
    };
    expect(section(home).buttons()).toEqual(["Disconnect"]);
  });

  it("shows the home's flow in the steps' place", () => {
    const home = cloud();
    home.connect.flow = {
      provider: "google",
      grants: ["mail"],
      state: { kind: "starting" },
    };
    const { lines, providers, step } = section(home);
    expect(lines()).toContain("Opening the sign-in…");
    expect(providers()).toEqual([]);
    expect(step()).toBeNull();
  });
});
