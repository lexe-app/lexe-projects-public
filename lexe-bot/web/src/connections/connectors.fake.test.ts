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
 * `show` mounts a component on the fake in `scenario`. Settings follows the
 * live home. `read` returns the mounted component's words, lines and buttons.
 */
async function start(scenario: FakeScenario) {
  vi.resetModules();
  vi.spyOn(window, "open").mockReturnValue(null);
  const copied = vi
    .spyOn(navigator.clipboard, "writeText")
    .mockResolvedValue(undefined);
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
  const show = (which: keyof typeof components, connector?: string) => {
    unmountShown();
    const chat = views.chat?.id ?? "";
    const kind = which === "offer" ? "connector_offer" : "approval";
    const props =
      which === "settings"
        ? {
            get home() {
              return cloud();
            },
            place: connector
              ? { kind: "connector", id: connector }
              : { kind: "offers" },
          }
        : { chat, content: last(kind) };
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
  return {
    views,
    cloud,
    last,
    show,
    read,
    click,
    fill,
    said,
    send,
    open,
    copied,
    target,
  };
}

describe("connectors, on the fake", () => {
  it("connects HEY from the agent's offer, and says so", {
    timeout: 30_000,
  }, async () => {
    const { views, last, show, read, click, open } = await start(
      "connector_offer_waiting",
    );
    await open("Hatch's reply");
    await until(() => {
      expect(last("connector_offer")).toBeDefined();
      expect(views.settings).toMatchObject({
        mode: "auto",
        send: { mode: "ask" },
      });
    });

    const does =
      "The agent can reach your mail, calendar and to-dos through HEY's own " +
      "tools. It asks before using tools that may send to other people. " +
      "Your Settings let it go ahead without asking for other changes. " +
      "Some tools still ask every time.";
    expect(show("offer")).toMatchObject({
      text: expect.stringMatching(/^Connect HEY/),
      lines: [WHY, does],
      buttons: ["Not now", "Continue"],
    });
    click("Continue");
    expect(read().lines).toContain("mcp.hey.com, run by 37signals");
    expect(read().lines).toContain(does);
    expect(read().text).not.toContain(
      "asks before a tool that changes anything",
    );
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

  it("names another account in the offer before sign-in", {
    timeout: 30_000,
  }, async () => {
    const { cloud, last, show, read, click, open } = await start(
      "connector_another_waiting",
    );
    await open("Work mail at HEY");
    await until(() => expect(last("connector_offer")).toBeDefined());
    const offer = show("offer").text;
    expect(offer).toMatch(/^Connect HEY work/);
    expect(offer).toContain("through HEY's own tools");
    click("Continue");
    expect(read().text).toContain("Connect HEY work");
    expect(read().text).toContain("through HEY's own tools");
    expect(read().text).not.toContain("Account name");
    click("Agree and continue");
    await until(() => {
      expect(last("connector_offer")).toMatchObject({
        state: { kind: "connected" },
      });
      expect(cloud().connectors.map(({ name }) => name)).toEqual([
        "HEY",
        "HEY work",
      ]);
    });
    expect(show("offer").text).toBe("Connected HEY work");
  });

  it("allows HEY's to-do tool always, until Ask again", {
    timeout: 30_000,
  }, async () => {
    const { cloud, last, show, click, said, send, open, target } = await start(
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
    show("settings", hey()!.id);
    for (const summary of target.querySelectorAll<HTMLElement>(
      ".tools summary",
    )) {
      summary.click();
    }
    expect(tools()).toContain("Add a to-do Always allowed Ask again");
    expect(tools()).toContain("Send an email Always asks first");
    click("Ask again");
    await until(() => expect(tool("add_todo")?.always_allowed).toBe(false));
    await send(todo);
    await until(asked);
    expect(show("approval").buttons).toEqual(offersAlways);
  });

  it("shows the groups and their counts before any group is opened", {
    timeout: 30_000,
  }, async () => {
    const { cloud, show, target } = await start("connectors_connected");
    const connector = (name: string) =>
      cloud().connectors.find((c) => c.name === name);
    await until(() => expect(connector("Tasks")).toBeDefined());

    const groups = () => [
      ...target.querySelectorAll<HTMLDetailsElement>(".tools"),
    ];
    const headings = () =>
      groups().map((group) => words(group.querySelector("summary")!));
    const { lines } = show("settings", connector("HEY")!.id);
    expect(lines).toContain("mcp.hey.com · 4 tools");
    expect(headings()).toEqual(["Reads (2)", "Writes (1)", "Sends (1)"]);
    expect(groups().every((group) => !group.open)).toBe(true);
    const reads = groups()[0];
    const summary = reads.querySelector("summary")!;
    summary.focus();
    expect(document.activeElement).toBe(summary);
    summary.click();
    expect(reads.open).toBe(true);
    expect([...reads.querySelectorAll(".tool")].map(words)).toEqual([
      "Search mail",
      "List contacts",
    ]);
    expect(
      groups()
        .slice(1)
        .every((group) => !group.open),
    ).toBe(true);

    show("settings", connector("Fastmail")!.id);
    expect(headings()).toEqual(["Reads (1)", "Other (1)"]);
    expect(groups().every((group) => !group.open)).toBe(true);

    show("settings", connector("Tasks")!.id);
    expect(headings()).toEqual(["Its tools"]);
    const flat = groups()[0];
    expect(flat.open).toBe(false);
    flat.querySelector("summary")!.click();
    expect(flat.open).toBe(true);
    expect([...flat.querySelectorAll(".tool")].map(words)).toEqual([
      "List tasks Asks first",
      "Add a task Asks first",
    ]);
  });

  it("says why a server added by its address didn't connect", {
    timeout: 30_000,
  }, async () => {
    const { cloud, show, click, fill } = await start("connectors_connected");
    await until(() => {
      expect(cloud().connectors).toHaveLength(4);
      expect(
        cloud().connectors.find((c) => c.name === "Fastmail"),
      ).toMatchObject({
        listed: "fastmail",
        service: { key: "fastmail", host: "api.fastmail.com" },
      });
    });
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

  it("copies TickTick's browser sign-in, cancels, then retries automatically", {
    timeout: 30_000,
  }, async () => {
    const { cloud, show, read, click, copied } =
      await start("connections_none");
    const tab = { location: { href: "about:blank" }, close: vi.fn() };
    vi.mocked(window.open).mockReturnValue(tab as unknown as Window);
    const flow = () => cloud().connect.flow;
    const connectTickTick = () =>
      document.querySelector<HTMLButtonElement>(
        '[aria-label="Connect TickTick"]',
      );
    const tickTick = async () => {
      await until(() => expect(connectTickTick()?.disabled).toBe(false));
      connectTickTick()!.click();
      await until(() =>
        expect(read().buttons).toContain("Use an API token instead"),
      );
      return document.querySelector<HTMLInputElement>(".check input")!;
    };
    const opened = async () => {
      await until(() => {
        expect(flow()?.state.kind).toBe("open");
        expect(read().buttons).toContain("Copy sign-in link");
      });
      const current = flow()!;
      expect(current.provider).toBe("unknown");
      expect(current.connector).toBe("TickTick");
      expect(current.grants).toEqual([]);
      expect(current.pasted).toBe(false);
      if (current.state.kind !== "open") throw new Error("No open sign-in");
      return current.state.link;
    };

    await until(() => {
      const listed = cloud().connect.listed;
      expect(listed?.some((s) => s.key === "ticktick")).toBe(true);
    });
    show("settings");
    const manual = await tickTick();
    expect(manual.checked).toBe(false);
    manual.click();
    expect(manual.checked).toBe(true);
    expect(flow() === null).toBe(true);
    click("Agree and continue");
    const first = await opened();
    expect(copied.mock.calls.length).toBe(0);
    click("Copy sign-in link");
    expect(copied.mock.calls.length).toBe(1);
    expect(copied.mock.calls[0][0] === first).toBe(true);
    expect(document.body.innerHTML.includes(first)).toBe(false);
    expect(window.open).not.toHaveBeenCalled();
    click("Cancel");
    await until(() => expect(flow() === null).toBe(true));

    const retry = await tickTick();
    expect(retry.checked).toBe(false);
    click("Agree and continue");
    expect(window.open).toHaveBeenCalledExactlyOnceWith(
      "about:blank",
      "_blank",
    );
    const second = await opened();
    expect(second !== first && tab.location.href === second).toBe(true);
    await until(() => {
      expect(flow()?.state.kind).toBe("connected");
      const connected = cloud().connectors.find((c) => c.listed === "ticktick");
      expect(connected?.state.kind).toBe("connected");
      expect(read().buttons).not.toContain("Copy sign-in link");
    });
    expect(copied.mock.calls.length).toBe(1);
    expect(tab.close).not.toHaveBeenCalled();
  });

  it("signs in to TickTick again by a pasted token, in Settings", {
    timeout: 30_000,
  }, async () => {
    const { cloud, show, click, fill, copied } = await start(
      "connectors_connected",
    );
    const ticktick = () =>
      cloud().connectors.find((c) => c.name === "TickTick");
    await until(() => expect(ticktick()).toBeDefined());

    const { lines } = show("settings", ticktick()!.id);
    expect(lines).toContain("TickTick");
    expect(lines).toContain("TickTick refused the token.");
    click("Sign in again");
    click("Use an API token instead");
    expect(document.querySelector(".check input")).toBeNull();
    fill("input[type=password]", "tt-token");
    click("Agree and continue");
    await until(() => {
      expect(ticktick()?.state.kind).toBe("connected");
      expect(cloud().connect.flow?.state.kind).toBe("connected");
    });
    expect(window.open).not.toHaveBeenCalled();
    expect(copied.mock.calls.length).toBe(0);
    expect(show("settings", ticktick()!.id).lines).not.toContain(
      "TickTick refused the token.",
    );
  });
});
