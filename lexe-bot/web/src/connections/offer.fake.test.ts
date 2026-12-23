// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });
const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();
const PROVIDERS = ["Continue with Google", "Continue with Microsoft"];
/** What the agent may do with mail, where the send setting asks. */
const MAIL =
  "The agent can read your mail and write drafts, and always asks before it " +
  "sends any mail.";
/** Why the fake agent asks for mail. */
const MAIL_WHY = "To find Acme's invoice in your mail";

let unmountCard = () => {};
afterEach(() => {
  unmountCard();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * The fake in `scenario`, and the offer card of its open chat, as the offer
 * stands when `card` mounts it: its words, lines and buttons, which `click`
 * uses.
 */
async function start(scenario: FakeScenario) {
  vi.resetModules();
  // `signIn`'s tests cover the link, so here the browser blocks each tab.
  vi.spyOn(window, "open").mockReturnValue(null);
  const { views, dispatch } = await startFake(scenario);
  // The card, after the fake, so that both use the same Svelte and views.
  const { flushSync, mount, unmount } = await import("svelte");
  const Card = (await import("./OfferCard.svelte")).default;
  await until(() => expect(views.homes.length).toBeGreaterThan(0));

  /** The chat's last offer. */
  const offer = () =>
    views.blocks.items.findLast((block) => block.content.kind === "offer");
  const target = document.body.appendChild(document.createElement("div"));
  const card = () => {
    unmountCard();
    const { content } = offer()!;
    if (content.kind !== "offer") throw new Error("Not an offer");
    const chat = views.chat!.id;
    const shown = mount(Card, { target, props: { chat, content } });
    unmountCard = () => unmount(shown);
    flushSync();
    const all = (selector: string) =>
      [...target.querySelectorAll(selector)].map(words);
    return { text: words(target), lines: all("p"), buttons: all("button") };
  };
  const click = (name: string) => {
    const buttons = [...target.querySelectorAll("button")];
    buttons.find((b) => words(b) === name)!.click();
    flushSync();
  };
  /** Asks the agent for `text` in the open chat, or a new one. */
  const ask = (text: string) =>
    dispatch({ kind: "send", chat: views.chat?.id ?? null, text, model: null });
  /** The cloud home's flow's state, as the card shows it. */
  const flow = () =>
    views.homes.find((home) => home.name === "Cloud")?.connect.flow?.state.kind;
  /**
   * Opens the chat that `offer_waiting`, `offer_adding` or `send_auto`
   * leaves at its offer.
   */
  const openAcme = async () => {
    const acme = () => views.chats.find((c) => c.title === "Acme's invoice");
    await until(() => expect(acme()).toBeDefined());
    dispatch({ kind: "open_chat", chat: acme()!.id });
    await until(() => expect(offer()).toBeDefined());
  };
  return { views, offer, card, click, ask, flow, openAcme };
}

describe("the agent's offer to connect, on the fake", () => {
  it("connects the user's mail at Google, and says so", {
    timeout: 30_000,
  }, async () => {
    const { offer, card, click, flow, openAcme } = await start("offer_waiting");
    await openAcme();

    expect(card()).toMatchObject({
      text: expect.stringContaining("Connect your mail"),
      buttons: ["Not now", ...PROVIDERS],
    });
    click("Continue with Google");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("open"));
    expect(card()).toMatchObject({
      text: expect.stringContaining("Finish signing in at Google."),
      buttons: ["Open the sign-in", "Cancel"],
    });

    // The fake's user comes back from Google, and the call goes on.
    await until(() =>
      expect(offer()?.content).toMatchObject({
        state: { kind: "connected" },
      }),
    );
    expect(card()).toEqual({
      text: "Connected user@example.com",
      lines: ["Connected user@example.com"],
      buttons: [],
    });
  });

  it("says what the settings let it do with mail, as they change", {
    timeout: 30_000,
  }, async () => {
    const { views, card, openAcme } = await start("send_auto");
    const { setSettings } = await import("../lib/views.svelte");
    await openAcme();
    expect(card().lines).toEqual([
      "To find Acme's invoice in your work mail",
      "The agent can read your mail and write drafts, and sends mail without " +
        'asking you first. To have it ask, change "Before the agent sends ' +
        'mail or invites people" in Settings.',
    ]);
    setSettings(views.settings!, { mode: "ask" });
    await until(() => expect(views.settings?.mode).toBe("ask"));
    expect(card().lines.at(-1)).toBe(
      "The agent can read your mail and write drafts. It asks before it " +
        "sends mail in a chat, but not in a routine that goes ahead without " +
        'asking. To have it always ask, change "Before the agent sends mail ' +
        'or invites people" in Settings.',
    );
    setSettings(views.settings!, { send: "ask" });
    await until(() => expect(views.settings?.send.mode).toBe("ask"));
    expect(card().lines.at(-1)).toBe(MAIL);
  });

  it("says why it asks, and what it adds to a connected account", {
    timeout: 30_000,
  }, async () => {
    const { card, openAcme } = await start("offer_adding");
    await openAcme();
    expect(card()).toMatchObject({
      lines: [
        "To find Acme's invoice in user@example.com",
        "user@example.com is connected for calendar. This adds mail.",
        MAIL,
      ],
      buttons: ["Not now", "Continue with Google"],
    });
  });

  it("is skipped by a message sent while it waits", {
    timeout: 30_000,
  }, async () => {
    const { views, offer, card, ask, openAcme } = await start("offer_waiting");
    await openAcme();

    ask("Never mind that");
    await until(() =>
      expect(offer()?.content).toMatchObject({ state: { kind: "moved_on" } }),
    );
    expect(card()).toEqual({
      text: "Skipped",
      lines: ["Skipped"],
      buttons: [],
    });

    // The message is taken, and the fake answers it.
    const reply =
      "Okay, leaving that. (The fake agent says this to any message sent " +
      "while a call waits.)";
    await until(() =>
      expect(views.blocks.items.at(-1)?.content).toMatchObject({
        kind: "assistant",
        markdown: [{ kind: "paragraph", inlines: [{ text: reply }] }],
      }),
    );
    const blocks = views.blocks.items.map((block) => block.content);
    expect(blocks.at(-2)).toMatchObject({
      kind: "user",
      text: "Never mind that",
    });
    expect(blocks.map((block) => block.kind)).not.toContain("pending_send");
  });

  it("offers files at the providers that grant them", {
    timeout: 30_000,
  }, async () => {
    const { offer, card, click, ask, flow } = await start("connections_none");
    ask("Find the menu in my files");
    await until(() => expect(offer()).toBeDefined());
    expect(card()).toMatchObject({
      text: expect.stringContaining("Connect your files"),
      buttons: [
        "Not now",
        "Continue with Google",
        "Continue with Microsoft",
        "Continue with Dropbox",
      ],
    });
    click("Continue with Dropbox");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("open"));
    expect(card().text).toContain("Finish signing in at Dropbox.");
  });

  it("says why a home can't connect", { timeout: 30_000 }, async () => {
    const { offer, card, ask } = await start("connections_unavailable");
    ask("Find Acme's invoice in my mail");
    await until(() => expect(offer()).toBeDefined());
    expect(card()).toMatchObject({
      lines: [MAIL_WHY, MAIL, "Cloud couldn't open your connected accounts."],
      buttons: ["Not now"],
    });
  });

  it("says why a flow failed, and offers it again", {
    timeout: 30_000,
  }, async () => {
    const { offer, card, click, ask, flow } = await start("connection_fails");
    ask("What's on my calendar today?");
    await until(() => expect(offer()).toBeDefined());
    card();
    click("Continue with Google");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("failed"));
    const { text, lines, buttons } = card();
    expect(text).toContain("Connect your calendar");
    expect(lines).toEqual([
      "To see what's on your calendar",
      "The agent can read and change the events in your calendar.",
      "You said no at Google, so nothing was connected.",
    ]);
    expect(buttons).toEqual(["Not now", ...PROVIDERS]);
    expect(offer()?.content).toMatchObject({ state: { kind: "waiting" } });
  });

  it("says a sign-in expired, and offers it again", {
    timeout: 30_000,
  }, async () => {
    const { offer, card, click, ask, flow } = await start("connection_expires");
    ask("Find Acme's invoice in my mail");
    await until(() => expect(offer()).toBeDefined());
    card();
    click("Continue with Microsoft");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("expired"));
    const { text, buttons } = card();
    expect(text).toContain("The sign-in at Microsoft took too long.");
    expect(buttons).toContain("Continue with Microsoft");
  });

  it("shows the home's open flow, which Cancel stops", {
    timeout: 30_000,
  }, async () => {
    const { offer, card, click, ask, flow } = await start(
      "connection_flow_open",
    );
    ask("Find Acme's invoice in my mail");
    await until(() => expect(offer()).toBeDefined());
    expect(card().text).toContain("Finish signing in at Google.");
    click("Cancel");
    await until(() => expect(flow()).toBeUndefined());
    expect(card().buttons).toContain("Continue with Google");
  });

  it("is declined by Not now", { timeout: 30_000 }, async () => {
    const { offer, card, click, ask } = await start("connections_none");
    ask("What's on my calendar today?");
    await until(() => expect(offer()).toBeDefined());
    card();
    click("Not now");
    await until(() =>
      expect(offer()?.content).toMatchObject({ state: { kind: "declined" } }),
    );
    expect(card()).toEqual({
      text: "Not now",
      lines: ["Not now"],
      buttons: [],
    });
  });

  it("goes ahead where a connection grants it", {
    timeout: 30_000,
  }, async () => {
    const { offer, card, ask } = await start("mail_connected");
    ask("Find Acme's invoice in my mail");
    await until(() => expect(offer()).toBeDefined());
    expect(card()).toEqual({
      text: "Connected user@example.com",
      lines: ["Connected user@example.com"],
      buttons: [],
    });
  });

  it("waits while its connection is broken, until it is connected again", {
    timeout: 30_000,
  }, async () => {
    const { offer, card, click, ask, flow } = await start("connection_broken");
    ask("Find Acme's invoice in my mail");
    await until(() => expect(offer()).toBeDefined());
    expect(card()).toMatchObject({
      lines: [MAIL_WHY, MAIL],
      buttons: ["Not now", ...PROVIDERS],
    });

    click("Continue with Google");
    click("Agree and continue");
    await until(() => expect(flow()).toBe("open"));
    await until(() =>
      expect(offer()?.content).toMatchObject({
        state: { kind: "connected", address: "user@example.com" },
      }),
    );
    expect(card()).toEqual({
      text: "Connected user@example.com",
      lines: ["Connected user@example.com"],
      buttons: [],
    });
  });
});
