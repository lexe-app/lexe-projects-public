// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Block, FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

vi.mock("../ui/confirm", () => ({ confirmDialog: async () => true }));

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });
const words = (e: Element) => e.textContent?.replace(/\s+/g, " ").trim();
/** Why the fake agent offers HEY. */
const WHY = "To look for Hatch's reply in your HEY mail";
/** The fake agent's reply once HEY's tool adds a to-do. */
const TODO_ADDED = "It's on your to-dos at HEY: Pay Hatch's invoice.";

let unmountShown = () => {};
afterEach(() => {
  unmountShown();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * The fake in `scenario`, and `show`, which mounts a component as the views
 * stand, and `read`, of what it shows since: its words, lines and buttons,
 * which `click` and `fill` use.
 */
async function start(scenario: FakeScenario) {
  vi.resetModules();
  // `signIn`'s tests cover the link, so here the browser blocks each tab.
  vi.spyOn(window, "open").mockReturnValue(null);
  const { views, dispatch } = await startFake(scenario);
  // The components, after the fake, so that all use the same Svelte and
  // views.
  const { flushSync, mount, unmount } = await import("svelte");
  const components = {
    approval: (await import("../chat/Approval.svelte")).default,
    offer: (await import("./ConnectorOfferCard.svelte")).default,
    settings: (await import("./HomeConnections.svelte")).default,
  };
  await until(() => expect(views.homes.length).toBeGreaterThan(0));

  const target = document.body.appendChild(document.createElement("div"));
  const cloud = () => views.homes.find((home) => home.name === "Cloud")!;
  /** The open chat's last block of `kind`. */
  const last = (kind: Block["content"]["kind"]) =>
    views.blocks.items.findLast((block) => block.content.kind === kind)
      ?.content;
  const show = (which: keyof typeof components) => {
    unmountShown();
    const chat = views.chat?.id ?? "";
    const kind = which === "offer" ? "connector_offer" : "approval";
    const props =
      which === "settings" ? { home: cloud() } : { chat, content: last(kind) };
    // biome-ignore lint/suspicious/noExplicitAny: each takes its own props.
    const shown = mount(components[which] as any, { target, props });
    unmountShown = () => unmount(shown);
    flushSync();
    return read();
  };
  const read = () => {
    const all = (selector: string) =>
      [...target.querySelectorAll(selector)].map(words);
    return { text: words(target), lines: all("p"), buttons: all("button") };
  };
  const click = (name: string) => {
    [...target.querySelectorAll("button")]
      .find((b) => words(b) === name)!
      .click();
    flushSync();
  };
  const fill = (selector: string, value: string) => {
    const field = target.querySelector<HTMLInputElement>(selector)!;
    field.value = value;
    field.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };
  /** How many of the agent's replies say `reply`. */
  const said = (reply: string) =>
    views.blocks.items.filter(
      ({ content }) =>
        content.kind === "assistant" &&
        JSON.stringify(content.markdown).includes(reply),
    ).length;
  /** Sends `text` in the open chat, once its turn ends. */
  const send = async (text: string) => {
    await until(() => expect(views.chat?.run).toBe("idle"));
    const chat = views.chat?.id ?? null;
    dispatch({ kind: "send", chat, text, model: null });
  };
  /** Opens the chat titled `title`, once it shows. */
  const open = async (title: string) => {
    const chat = () => views.chats.find((c) => c.title === title);
    await until(() => expect(chat()).toBeDefined());
    dispatch({ kind: "open_chat", chat: chat()!.id });
    await until(() => expect(views.blocks.items.length).toBeGreaterThan(0));
  };
  return { cloud, last, show, read, click, fill, said, send, open };
}

describe("connectors, on the fake", () => {
  it("connects HEY from the agent's offer, and says so", {
    timeout: 30_000,
  }, async () => {
    const { last, show, read, click, open } = await start(
      "connector_offer_waiting",
    );
    await open("Hatch's reply");
    await until(() => expect(last("connector_offer")).toBeDefined());

    expect(show("offer")).toMatchObject({
      text: expect.stringMatching(/^Connect HEY/),
      lines: [
        WHY,
        "The agent can reach your mail, calendar and to-dos through HEY's " +
          "own tools, and asks before a tool that changes anything.",
      ],
      buttons: ["Not now", "Continue"],
    });
    click("Continue");
    expect(read().lines).toContain("mcp.hey.com, run by 37signals");
    click("Agree and continue");
    await until(() =>
      expect(read().lines).toContain("Finish signing in at HEY."),
    );

    // The fake's user comes back from HEY, and the call goes on.
    await until(() =>
      expect(last("connector_offer")).toMatchObject({
        state: { kind: "connected" },
      }),
    );
    expect(show("offer")).toEqual({
      text: "Connected HEY",
      lines: ["Connected HEY"],
      buttons: [],
    });
  });

  it("allows HEY's to-do tool always, until Ask again", {
    timeout: 30_000,
  }, async () => {
    const { cloud, last, show, click, said, send, open } = await start(
      "connector_call_waiting",
    );
    await open("Thanking Hatch");
    await until(() => expect(last("approval")).toBeDefined());
    const hey = () => cloud().connectors.find((c) => c.name === "HEY");
    const tool = (name: string) => hey()?.tools.find((t) => t.name === name);

    // A send asks every time.
    expect(show("approval").buttons).toEqual(["Details", "Deny", "Allow"]);
    click("Allow");
    await until(() => expect(said("Sent. Hatch has your thanks.")).toBe(1));

    // A to-do asks until allowed always.
    const todo = "Add a to-do to pay Hatch's invoice";
    const offersAlways = ["Details", "Deny", "Always allow", "Allow"];
    const asked = () =>
      expect(last("approval")).toMatchObject({ state: { kind: "asked" } });
    await send(todo);
    await until(asked);
    expect(show("approval").buttons).toEqual(offersAlways);
    click("Always allow");
    await until(() => expect(said(TODO_ADDED)).toBe(1));
    expect(tool("add_todo")).toMatchObject({
      asks: false,
      always_allowed: true,
    });
    expect(tool("send_mail")).toMatchObject({ asks: true, always_asks: true });

    // Then the next asks no more.
    await send(todo);
    await until(() => expect(said(TODO_ADDED)).toBe(2));
    expect(last("approval")).toMatchObject({
      state: { kind: "answered", allow: true },
    });

    // Until Ask again, in Settings.
    const tools = () =>
      [...document.querySelectorAll(".tool")].map((row) => words(row));
    show("settings");
    expect(tools()).toContain("Add a to-do Always allowed Ask again");
    expect(tools()).toContain("Send an email Always asks first");
    click("Ask again");
    await until(() => expect(tool("add_todo")?.always_allowed).toBe(false));
    await send(todo);
    await until(asked);
    expect(show("approval").buttons).toEqual(offersAlways);
  });

  it("says why a server added by its address didn't connect", {
    timeout: 30_000,
  }, async () => {
    const { cloud, show, click, fill } = await start("connectors_connected");
    await until(() => expect(cloud().connectors.length).toBeGreaterThan(0));

    show("settings");
    click("Add");
    fill("input[type=url]", "https://tasks.invalid/mcp");
    click("Agree and continue");
    await until(() => expect(cloud().connect.flow?.state.kind).toBe("failed"));
    expect(show("settings").lines).toContain(
      "Couldn't connect tasks.invalid. Couldn't reach the server: no such " +
        "host.",
    );
  });

  it("signs in to TickTick again by a pasted token, in Settings", {
    timeout: 30_000,
  }, async () => {
    const { cloud, show, click, fill } = await start("connectors_connected");
    const ticktick = () =>
      cloud().connectors.find((c) => c.name === "TickTick");
    await until(() => expect(ticktick()).toBeDefined());

    const { lines } = show("settings");
    expect(lines).toContain("HEY");
    expect(lines).toContain("TickTick refused the token.");
    click("Sign in again");
    click("Use an API token instead");
    fill("input[type=password]", "tt-token");
    click("Agree and continue");
    await until(() => expect(ticktick()?.state).toEqual({ kind: "connected" }));
    expect(window.open).not.toHaveBeenCalled();
    expect(show("settings").lines).not.toContain("TickTick refused the token.");
  });
});
