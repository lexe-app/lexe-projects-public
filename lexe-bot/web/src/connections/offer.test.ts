// @vitest-environment happy-dom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  BlockContent,
  Client,
  ConnectState,
  Grant,
  HomeView,
  OfferState,
  SettingsView,
  Update,
} from "../../wasm/lexe_bot_wasm.js";
import { connect, views } from "../lib/views.svelte";
import { render } from "../test/mount.svelte";
import ConnectorOfferCard from "./ConnectorOfferCard.svelte";
import { DISCLOSED } from "./connections";
import type { ConnectorOffer } from "./connectors";
import OfferCard from "./OfferCard.svelte";

const sent: Record<string, unknown>[] = [];
/** Gives the card an update, as the core does. */
let update: (update: Update) => void = () => {};
connect({
  subscribe(apply: (update: Update) => void) {
    update = apply;
  },
  dispatch: (intent: Record<string, unknown>) => sent.push(intent),
} as unknown as Client);

/**
 * What the agent may do with mail where the send setting asks, and in `auto`
 * mode where it doesn't, as the core writes them.
 */
const ASKS =
  "The agent can read your mail and write drafts, and always asks before it " +
  "sends any mail.";
const SENDS =
  "The agent can read your mail and write drafts, and sends mail without " +
  'asking you first. To have it ask, change "Before the agent sends mail or ' +
  'invites people" in Settings.';
/** The settings, whose send setting says `mail` of connected mail. */
const settings = (mail: string) => ({ send: { mail } }) as SettingsView;

// `signIn`'s tests cover the link, so here the browser blocks each tab.
beforeEach(() => {
  views.settings = settings(ASKS);
  vi.spyOn(window, "open").mockReturnValue(null);
});
afterEach(() => {
  sent.length = 0;
  views.homes = [];
  views.settings = null;
  vi.restoreAllMocks();
});

type Connect = HomeView["connect"];
const READY: Connect["can"] = {
  kind: "ready",
  providers: [
    { provider: "google", grants: ["mail", "calendar", "files"] },
    { provider: "microsoft", grants: ["mail", "calendar", "files"] },
    { provider: "dropbox", grants: ["files"] },
  ],
};

/** The cloud home, which can connect as `can` says, its flow at `state`. */
function cloud(can: Connect["can"], state?: ConnectState): HomeView {
  const flow = state && {
    provider: "google" as const,
    grants: ["mail" as const],
    connector: null,
    pasted: false,
    state,
  };
  return {
    id: "cloud",
    name: "Cloud",
    connections: [],
    connectors: [],
    connect: { can, flow: flow ?? null, listed: null },
  } as unknown as HomeView;
}

const offer = (
  state: OfferState = { kind: "waiting" },
  grant: Grant = "mail",
): Extract<BlockContent, { kind: "offer" }> => ({
  kind: "offer",
  call: "call-1",
  home: "cloud",
  grant,
  provider: null,
  why: null,
  adds: null,
  state,
});

/** Each button's words in `target`, in order. */
const buttonsIn = (target: Element) =>
  [...target.querySelectorAll("button")].map((b) => b.textContent?.trim());

/** The card for `content`, with its home as `home` has it, if known. */
function card(home: HomeView | null, content = offer()) {
  views.homes = home ? [home] : [];
  const page = render(OfferCard, { chat: "chat-1", content });
  return { ...page, buttons: () => buttonsIn(page.target) };
}

describe("an offer to connect, waiting", () => {
  it("says what it offers, with a button per provider", () => {
    const { lines, buttons, click } = card(cloud(READY));
    expect(lines()).toEqual([ASKS]);
    expect(buttons()).toEqual([
      "Not now",
      "Continue with Google",
      "Continue with Microsoft",
    ]);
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
  });

  it("says why it asks, and what it adds, under its title", () => {
    const why = "To look for the Hatch order in ada@example.com";
    const adds = "ada@example.com is connected for calendar. This adds mail.";
    const { lines } = card(cloud(READY), { ...offer(), why, adds });
    expect(lines()).toEqual([why, adds, ASKS]);
  });

  it("says of mail what the send setting allows, as it changes", () => {
    views.settings = settings(SENDS);
    const { lines } = card(cloud(READY));
    expect(lines()).toEqual([SENDS]);
    update({ kind: "settings", settings: settings(ASKS) });
    flushSync();
    expect(lines()).toEqual([ASKS]);
  });

  it("says nothing of mail until the settings come", () => {
    views.settings = null;
    const { lines } = card(cloud(READY));
    expect(lines()).toEqual([]);
    update({ kind: "settings", settings: settings(SENDS) });
    flushSync();
    expect(lines()).toEqual([SENDS]);
  });

  it("shows the provider it names alone", () => {
    const named = { ...offer(), provider: "microsoft" as const };
    const { buttons, click } = card(cloud(READY), named);
    expect(buttons()).toEqual(["Not now", "Continue with Microsoft"]);
    click("Continue with Microsoft");
    click("Agree and continue");
    expect(sent).toMatchObject([{ provider: "microsoft", grants: ["mail"] }]);
  });

  it("asks for its own grant alone, calendar as mail", () => {
    const { text, click } = card(cloud(READY), offer(undefined, "calendar"));
    expect(text()).toContain("Connect your calendar");
    expect(text()).toContain("read and change the events in your calendar");
    click("Continue with Google");
    click("Agree and continue");
    expect(sent).toMatchObject([{ grants: ["calendar"] }]);
  });

  it("offers files only where a connection can grant them", () => {
    const { text, buttons, click } = card(
      cloud(READY),
      offer(undefined, "files"),
    );
    expect(text()).toContain("Connect your files");
    expect(text()).toContain("never changes or deletes a file.");
    expect(buttons()).toEqual([
      "Not now",
      "Continue with Google",
      "Continue with Microsoft",
      "Continue with Dropbox",
    ]);
    click("Continue with Dropbox");
    click("Agree and continue");
    expect(sent).toMatchObject([{ provider: "dropbox", grants: ["files"] }]);
  });

  it("offers nothing while the core doesn't know", () => {
    const laptop = { ...cloud(null), kind: "machine" } as HomeView;
    for (const home of [cloud(null), laptop, null]) {
      expect(card(home).buttons()).toEqual(["Not now"]);
      document.body.replaceChildren();
    }
  });

  it("says why the home can't connect, in the buttons' place", () => {
    const why = "This home's connections can't be read right now.";
    const { lines, buttons } = card(cloud({ kind: "unavailable", why }));
    expect(lines()).toContain(why);
    expect(buttons()).toEqual(["Not now"]);
  });

  it("answers Not now as a denial of its call", () => {
    const { click } = card(cloud(READY));
    click("Not now");
    expect(sent).toEqual([
      { kind: "approve", chat: "chat-1", call: "call-1", allow: false },
    ]);
  });
});

describe("the step before an offer's sign-in", () => {
  it("shows in the buttons' place, and sends nothing", () => {
    const { target, text, buttons, click, control } = card(cloud(READY));
    click("Continue with Google");
    // The offer's grant alone, which the user doesn't tick, under no
    // heading.
    expect(text()).toMatch(
      /^Connect your mail\s*Connect a Google account\s*Mail\s*The agent can read your mail/,
    );
    expect(target.querySelector("input")).toBeNull();
    // Three lines, the words that matter in each bold.
    const disclosed = target.querySelectorAll(".disclosed li");
    expect([...disclosed].map((line) => line.textContent)).toEqual([
      "Only your agent can use this access. Lexe can't.",
      "What the agent reads goes to the AI model, in a hardware enclave at " +
        "Tinfoil. Neither Tinfoil nor Lexe can read it.",
      "Never used for ads or to train a model. Disconnect any time in " +
        "Settings.",
    ]);
    const bold = [...target.querySelectorAll(".disclosed strong")];
    expect(bold.map((part) => part.textContent)).toEqual(
      DISCLOSED.map((line) => line.bold),
    );
    expect(buttons()).toEqual(["Agree and continue", "Cancel"]);
    const policy = control("Privacy policy");
    expect(policy.getAttribute("href")).toBe("https://lexe.bot/privacy");
    expect(policy.getAttribute("target")).toBe("_blank");
    expect(sent).toEqual([]);
    expect(window.open).not.toHaveBeenCalled();
  });

  it("says of mail what the send setting allows, once it is known", () => {
    views.settings = null;
    const { target, click } = card(cloud(READY));
    click("Continue with Google");
    /** The words of the one row, under "Mail". */
    const does = () => {
      const row = target.querySelector(".grant")!;
      expect(row.querySelector(".name")?.textContent).toBe("Mail");
      return row.querySelector(".does")?.textContent;
    };
    expect(does()).toBeUndefined();
    for (const line of [SENDS, ASKS]) {
      update({ kind: "settings", settings: settings(line) });
      flushSync();
      expect(does()).toBe(line);
    }
  });

  it("starts the flow on Agree and continue, whose click opens the tab", () => {
    const { buttons, click } = card(cloud(READY));
    click("Continue with Microsoft");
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
    // Until the flow starts, the buttons as they were.
    expect(buttons()).toContain("Continue with Microsoft");
  });

  it("goes back on Cancel, to the button that asked", () => {
    const { lines, buttons, click, control } = card(cloud(READY));
    click("Continue with Microsoft");
    expect(document.activeElement?.classList).toContain("connect");
    click("Cancel");
    expect(lines()).toEqual([ASKS]);
    expect(buttons()).toEqual([
      "Not now",
      "Continue with Google",
      "Continue with Microsoft",
    ]);
    expect(document.activeElement).toBe(control("Continue with Microsoft"));
    expect(sent).toEqual([]);
    expect(window.open).not.toHaveBeenCalled();
  });

  it("opens again on a refusal, saying why", () => {
    const { text, buttons, click } = card(cloud(READY));
    click("Continue with Microsoft");
    click("Agree and continue");
    const message = "This home can't connect Microsoft now";
    update({ kind: "error", error: { kind: "other", message } });
    flushSync();
    expect(text()).toContain("Connect a Microsoft account");
    expect(text()).toContain(`${message}.`);
    expect(buttons()).toEqual(["Agree and continue", "Cancel"]);
  });

  it("focuses the flow's panel on Agree and continue", () => {
    const { target, click } = card(cloud(READY));
    click("Continue with Google");
    click("Agree and continue");
    expect(document.activeElement).toBe(target.querySelector("[aria-live]"));
  });
});

describe("an offer to connect a service", () => {
  const ticktick: ConnectorOffer = {
    kind: "connector_offer",
    call: "call-1",
    home: "cloud",
    name: "TickTick",
    host: "mcp.ticktick.com",
    run_by: "TickTick",
    what: "tasks",
    target: { kind: "listed", key: "ticktick" },
    why: null,
    state: { kind: "waiting" },
  } as unknown as ConnectorOffer;

  it("opens its step again on a refusal, saying why", () => {
    views.homes = [cloud(READY)];
    const { target, text, click } = render(ConnectorOfferCard, {
      chat: "chat-1",
      content: ticktick,
    });
    click("Continue");
    click("Agree and continue");
    expect(sent).toMatchObject([
      {
        kind: "connect_connector",
        target: { kind: "listed", key: "ticktick" },
      },
    ]);
    const message = "This home doesn't offer that service";
    update({ kind: "error", error: { kind: "other", message } });
    flushSync();
    expect(text()).toContain("mcp.ticktick.com, run by TickTick");
    expect(text()).toContain(`${message}.`);
    expect(buttonsIn(target)).toEqual(["Agree and continue", "Cancel"]);
  });
});

describe("an offer, as its home's flow goes", () => {
  it("is busy while the sign-in opens, which Cancel stops", () => {
    const { lines, buttons, click } = card(cloud(READY, { kind: "starting" }));
    expect(lines()).toContain("Opening the sign-in…");
    expect(buttons()).toEqual(["Cancel"]);
    click("Cancel");
    expect(sent).toEqual([{ kind: "dismiss_connection", home: "cloud" }]);
  });

  it("waits for the sign-in at the provider, which Cancel stops", () => {
    const open = { kind: "open", link: "secret", expires_at: 0 } as const;
    const { lines, buttons, click } = card(cloud(READY, open));
    expect(lines()).toContain("Finish signing in at Google.");
    expect(buttons()).toEqual(["Open the sign-in", "Cancel"]);
    click("Cancel");
    expect(sent).toEqual([{ kind: "dismiss_connection", home: "cloud" }]);
  });

  const message = "You said no at Google, so nothing was connected";
  const error = { kind: "other", message };
  it.each([
    [
      { kind: "expired" },
      "The sign-in at Google took too long. Choose Google again to start " +
        "over.",
    ],
    [{ kind: "failed", error }, `${message}.`],
  ] as [ConnectState, string][])(
    "says it ended, %o, with the buttons again",
    (state, line) => {
      const { lines, buttons } = card(cloud(READY, state));
      expect(lines()).toContain(line);
      expect(buttons()).toContain("Continue with Google");
    },
  );

  it("takes away how its flow ended as a step opens", () => {
    const failed = { kind: "failed", error } as ConnectState;
    const { click } = card(cloud(READY, failed));
    click("Continue with Google");
    expect(sent).toEqual([{ kind: "dismiss_connection", home: "cloud" }]);
  });

  it("shows the home's one flow on each of its cards", () => {
    views.homes = [cloud(READY)];
    const first = render(OfferCard, { chat: "chat-1", content: offer() });
    const second = render(OfferCard, {
      chat: "chat-2",
      content: { ...offer(), call: "call-2" },
    });
    views.homes = [cloud(READY, { kind: "starting" })];
    flushSync();
    for (const { lines } of [first, second]) {
      expect(lines()).toContain("Opening the sign-in…");
    }
  });
});

describe("an offer that ended", () => {
  it.each([
    [
      { kind: "connected", address: "user@example.com" },
      "Connected user@example.com",
    ],
    [{ kind: "declined" }, "Not now"],
    [{ kind: "moved_on" }, "Skipped"],
  ] as [OfferState, string][])(
    "says it ended, %o, in one quiet line",
    (state, line) => {
      const { lines, buttons } = card(cloud(READY), offer(state));
      expect(lines()).toEqual([line]);
      expect(buttons()).toEqual([]);
    },
  );
});
