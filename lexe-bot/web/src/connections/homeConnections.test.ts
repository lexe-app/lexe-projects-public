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
  const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();
  const buttons = () => [...page.target.querySelectorAll("button")].map(words);
  /** The form's boxes at each provider, and whether each is ticked. */
  const ticked = () => {
    const form = page.target.querySelector("fieldset");
    if (!form) return null;
    const rows = [...form.querySelectorAll("fieldset")];
    const boxes = (row: Element) =>
      [...row.querySelectorAll("label")].map((label) => [
        words(label),
        label.querySelector("input")!.checked,
      ]);
    return Object.fromEntries(
      rows.map((row) => [
        row.getAttribute("aria-label"),
        Object.fromEntries(boxes(row)),
      ]),
    );
  };
  /** Clicks the box called `label` in `provider`'s row. */
  const tick = (provider: string, label: string) => {
    const row = page.target.querySelector(`[aria-label="${provider}"]`)!;
    [...row.querySelectorAll("label")]
      .find((l) => words(l) === label)!
      .querySelector("input")!
      .click();
    flushSync();
  };
  /** Whether each button can be pressed. */
  const enabled = () =>
    [...page.target.querySelectorAll("button")].map((b) => !b.disabled);
  return { ...page, buttons, ticked, tick, enabled };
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
      "Disconnected here. Google may still list lexe.bot: Remove it at Google",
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
  it("shows a row per provider, its grants ticked but its drive", () => {
    const { ticked, buttons } = section(cloud([], WITH_DROPBOX));
    expect(ticked()).toEqual({
      Google: { Mail: true, Calendar: true, Drive: false },
      Microsoft: { Mail: true, Calendar: true, OneDrive: false },
      // One grant needs no box.
      Dropbox: {},
    });
    expect(buttons()).toEqual([
      "Continue with Google",
      "Continue with Microsoft",
      "Continue with Dropbox",
    ]);
  });

  it("connects what is ticked at a provider, one at least", () => {
    const { tick, click, enabled } = section(cloud());
    tick("Microsoft", "Calendar");
    click("Continue with Microsoft");
    click("Agree and continue");
    expect(sent).toEqual([
      {
        kind: "connect",
        home: "cloud",
        provider: "microsoft",
        grants: ["mail"],
      },
    ]);

    tick("Microsoft", "Mail");
    expect(enabled()).toEqual([true, false]);
    tick("Microsoft", "Calendar");
    expect(enabled()).toEqual([true, true]);
  });

  it("asks for a drive once ticked, and Dropbox for files", () => {
    const { tick, click } = section(cloud([], WITH_DROPBOX));
    tick("Google", "Mail");
    tick("Google", "Drive");
    tick("Microsoft", "OneDrive");
    for (const provider of ["Google", "Microsoft", "Dropbox"]) {
      click(`Continue with ${provider}`);
      click("Agree and continue");
    }
    expect(sent).toMatchObject([
      { provider: "google", grants: ["calendar", "files"] },
      { provider: "microsoft", grants: ["mail", "calendar", "files"] },
      { provider: "dropbox", grants: ["files"] },
    ]);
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
    const { ticked } = section(cloud([], older));
    expect(ticked()).toEqual({ Google: { Mail: true, Calendar: true } });
  });

  it("shows why a home can't connect, and no form", () => {
    const why = "This home can't open its vault, so it connects nothing";
    const { lines, ticked } = section(
      cloud([connection()], { kind: "unavailable", why }),
    );
    expect(lines()).toContain(`${why}.`);
    expect(ticked()).toBeNull();
    // Its connections show all the same.
    expect(lines()).toContain("user@example.com");
  });

  it("says so when there is nothing to show or connect", () => {
    const { lines, text } = section(
      cloud([], { kind: "ready", providers: [] }),
    );
    expect(text()).toMatch(/^Connections/);
    expect(lines()).toEqual([
      "This home can't connect mail, calendar or files.",
    ]);
  });

  it("needs no such line beside a connection", () => {
    const { lines } = section(
      cloud([connection()], { kind: "ready", providers: [] }),
    );
    expect(lines()).toEqual(["user@example.com", "Google · Mail"]);
  });

  it("shows the step before the sign-in in the form's place", () => {
    const { lines, buttons, ticked, tick, click } = section(cloud());
    tick("Google", "Drive");
    click("Continue with Google");
    expect(ticked()).toBeNull();
    expect(lines()).toEqual([
      "Before you continue to Google",
      "The agent can read your mail and write drafts, and always asks " +
        "before it sends one.",
      "The agent can read your calendar and change its events.",
      "The agent can find and read your files, and add new ones. It never " +
        "changes or deletes one.",
      "The access goes to your cloud home, inside a confidential VM. " +
        "Lexe's servers keep it only sealed and can't use it.",
      "To answer you, the agent passes what it reads to the AI model, " +
        "which runs in a hardware enclave at Tinfoil. Neither Tinfoil nor " +
        "Lexe can read it.",
      "Nothing you connect is used for ads or to train a model. You can " +
        "disconnect in Settings at any time.",
    ]);
    expect(buttons()).toEqual(["Agree and continue", "Cancel"]);
    expect(sent).toEqual([]);
    expect(window.open).not.toHaveBeenCalled();

    click("Agree and continue");
    expect(window.open).toHaveBeenCalledExactlyOnceWith(
      "about:blank",
      "_blank",
    );
    expect(sent).toEqual([
      {
        kind: "connect",
        home: "cloud",
        provider: "google",
        grants: ["mail", "calendar", "files"],
      },
    ]);
  });

  it("goes back on Cancel to the form as it was ticked", () => {
    const { ticked, tick, click, control } = section(cloud());
    tick("Microsoft", "Calendar");
    click("Continue with Microsoft");
    click("Cancel");
    expect(ticked()).toEqual({
      Google: { Mail: true, Calendar: true, Drive: false },
      Microsoft: { Mail: true, Calendar: false, OneDrive: false },
    });
    expect(document.activeElement).toBe(control("Continue with Microsoft"));
    expect(sent).toEqual([]);
    expect(window.open).not.toHaveBeenCalled();
  });

  it("shows the step for Connect again too, of the connection's grants", () => {
    const broken: ConnectionView = {
      ...connection({ kind: "broken", why: "Refused." }),
      provider: "microsoft",
      grants: ["calendar"],
    };
    const { lines, buttons, click, control } = section(cloud([broken]));
    click("Connect again");
    expect(lines().slice(3, 5)).toEqual([
      "Before you continue to Microsoft",
      "The agent can read your calendar and change its events.",
    ]);
    expect(buttons()).toEqual([
      "Connect again",
      "Disconnect",
      "Agree and continue",
      "Cancel",
    ]);
    expect(sent).toEqual([]);

    click("Cancel");
    expect(document.activeElement).toBe(control("Connect again"));
    expect(buttons()).toEqual([
      "Connect again",
      "Disconnect",
      "Continue with Google",
      "Continue with Microsoft",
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

  it("shows the home's flow in the form's place", () => {
    const home = cloud();
    home.connect.flow = {
      provider: "google",
      grants: ["mail"],
      state: { kind: "starting" },
    };
    const { lines, ticked } = section(home);
    expect(lines()).toContain("Opening the sign-in…");
    expect(ticked()).toBeNull();
  });
});
