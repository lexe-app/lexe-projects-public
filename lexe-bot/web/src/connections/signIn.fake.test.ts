// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { startFake } from "../test/fake";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 10 });

/** A tab as a browser opens one, which records where it goes. */
function fakeTab() {
  return {
    opener: {} as unknown,
    closed: false,
    location: { href: "about:blank" },
    close() {
      this.closed = true;
    },
  };
}

let unmountCard = () => {};
afterEach(() => {
  unmountCard();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

/**
 * The fake in `scenario`, and an offer card of its cloud home's on the
 * page, with every tab the page opens, and all it logs or copies.
 */
async function start(scenario: FakeScenario = "connections_none") {
  vi.resetModules();
  const tabs: ReturnType<typeof fakeTab>[] = [];
  const open = vi.spyOn(window, "open").mockImplementation(() => {
    tabs.push(fakeTab());
    return tabs.at(-1) as unknown as Window;
  });
  const logged = (["log", "info", "warn", "error", "debug"] as const).map(
    (level) => vi.spyOn(console, level).mockImplementation(() => {}),
  );
  const copied = vi
    .spyOn(navigator.clipboard, "writeText")
    .mockResolvedValue(undefined);

  const { views } = await startFake(scenario);
  const { flushSync, mount, unmount } = await import("svelte");
  const Card = (await import("./OfferCard.svelte")).default;
  const signIn = await import("./signIn");
  await until(() => expect(views.homes.length).toBeGreaterThan(0));
  const cloud = views.homes.find((home) => home.name === "Cloud")!;

  const target = document.body.appendChild(document.createElement("div"));
  const content = {
    kind: "offer",
    call: "call",
    home: cloud.id,
    grant: "mail",
    provider: null,
    why: null,
    adds: null,
    state: { kind: "waiting" },
  } as const;
  const card = mount(Card, { target, props: { chat: "chat", content } });
  unmountCard = () => unmount(card);
  flushSync();

  const flow = () => views.homes.find((h) => h.id === cloud.id)?.connect.flow;
  /** The tabs and explicit clipboard writes are checked separately. */
  const leaked = (link: string) => {
    flushSync();
    const written = [
      document.documentElement.outerHTML,
      location.href,
      JSON.stringify(history.state),
      document.title,
      document.cookie,
      JSON.stringify({ ...localStorage }),
      JSON.stringify({ ...sessionStorage }),
      JSON.stringify(logged.map((spy) => spy.mock.calls)),
    ];
    return written.some((text) => text.includes(link));
  };
  const click = (name: string) => {
    const buttons = [...target.querySelectorAll("button")];
    buttons.find((b) => b.textContent?.trim() === name)!.click();
    flushSync();
  };
  return {
    signIn,
    open,
    tabs,
    flow,
    leaked,
    click,
    cloud,
    copied,
    target,
  };
}

describe("a provider's sign-in, on the fake", () => {
  it("goes to the click's tab, and nowhere else", {
    timeout: 30_000,
  }, async () => {
    const { open, tabs, flow, leaked, click, copied } = await start();
    // The step before the sign-in opens nothing, and the click that agrees
    // opens the tab.
    click("Continue with Google");
    expect(open).not.toHaveBeenCalled();
    click("Agree and continue");
    expect(open).toHaveBeenCalledExactlyOnceWith("about:blank", "_blank");
    expect(tabs[0].opener).toBeNull();

    await until(() => expect(flow()?.state.kind).toBe("open"));
    const state = flow()?.state;
    const link = state?.kind === "open" ? state.link : "";
    expect(link.length > 0).toBe(true);
    expect(tabs[0].location.href === link).toBe(true);
    expect(copied.mock.calls.length).toBe(0);
    expect(leaked(link)).toBe(false);

    // A tab the browser blocked leaves the button, which opens another.
    click("Open the sign-in");
    expect(tabs.length).toBe(2);
    expect(tabs[1].location.href === link).toBe(true);
    expect(leaked(link)).toBe(false);

    // The fake's user comes back from Google: the flow connected.
    await until(() => expect(flow()?.state.kind).toBe("connected"));
    expect(leaked(link)).toBe(false);
    expect(copied.mock.calls.length).toBe(0);
  });

  it("waits for Copy when the user chooses another browser", {
    timeout: 30_000,
  }, async () => {
    const { open, flow, leaked, click, copied, target } = await start();
    click("Continue with Google");
    target.querySelector<HTMLInputElement>("input[type=checkbox]")!.click();
    expect(flow()?.state.kind).toBeUndefined();
    click("Agree and continue");
    await until(() => expect(flow()?.state.kind).toBe("open"));
    const state = flow()?.state;
    if (state?.kind !== "open") throw new Error("No open sign-in");
    expect(leaked(state.link)).toBe(false);
    expect(copied.mock.calls.length).toBe(0);
    click("Copy sign-in link");
    expect(copied.mock.calls.length).toBe(1);
    expect(copied.mock.calls[0][0] === state.link).toBe(true);
    await until(() =>
      expect(target.querySelector('[role="status"]')?.textContent).toBe(
        "Sign-in link copied.",
      ),
    );
    expect(open).not.toHaveBeenCalled();
    expect(leaked(state.link)).toBe(false);
    await until(() => {
      expect(flow()?.state.kind).toBe("connected");
      expect(target.querySelector('[role="status"]')).toBeNull();
    });
  });

  it("closes the click's tab if the flow ends without a sign-in", {
    timeout: 30_000,
  }, async () => {
    const { tabs, flow, click } = await start();
    click("Continue with Google");
    click("Agree and continue");
    await until(() => expect(flow()?.state.kind).toBe("starting"));
    expect(tabs[0].closed).toBe(false);
    click("Cancel");
    expect(tabs[0].closed).toBe(true);
    await until(() => expect(flow()).toBeNull());
  });

  it("closes the click's tab, and says why, if the core refuses it", {
    timeout: 30_000,
  }, async () => {
    const { signIn, tabs, flow, cloud } = await start("connectors_connected");
    const refused = vi.fn();
    const url = "https://me:secret@mcp.example.com/mcp";
    const target = { kind: "address", url, name: null } as const;
    signIn.connectConnector(cloud.id, target, null, "automatic", refused);
    expect(tabs.length).toBe(1);

    await until(() =>
      expect(refused).toHaveBeenCalledExactlyOnceWith(
        expect.objectContaining({
          message: "Take the sign-in out of the address and use an API token",
        }),
      ),
    );
    expect(tabs[0].closed).toBe(true);
    expect(flow()).toBeNull();
  });

  it("leaves a flow open before the page loaded to Open the sign-in", {
    timeout: 30_000,
  }, async () => {
    const { open, tabs, flow, click } = await start("connection_flow_open");
    await until(() => expect(flow()?.state.kind).toBe("open"));
    expect(open).not.toHaveBeenCalled();

    click("Open the sign-in");
    const state = flow()?.state;
    const link = state?.kind === "open" ? state.link : "";
    expect(tabs.length).toBe(1);
    expect(tabs[0].location.href === link).toBe(true);
  });
});
