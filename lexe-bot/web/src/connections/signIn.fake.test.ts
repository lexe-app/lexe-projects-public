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
    (level) => vi.spyOn(console, level),
  );
  const copied = vi.fn(async (_: string) => {});
  Object.defineProperty(navigator, "clipboard", {
    value: { writeText: copied },
    configurable: true,
  });

  const { views, dispatch } = await startFake(scenario);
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
  /** Whether `link` shows anywhere this page writes, but the tabs it opened. */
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
      JSON.stringify(copied.mock.calls),
    ];
    return written.some((text) => text.includes(link));
  };
  const click = (name: string) => {
    const buttons = [...target.querySelectorAll("button")];
    buttons.find((b) => b.textContent?.trim() === name)!.click();
    flushSync();
  };
  return { views, dispatch, signIn, open, tabs, flow, leaked, click, cloud };
}

describe("a provider's sign-in, on the fake", () => {
  it("goes to the click's tab, and nowhere else", {
    timeout: 30_000,
  }, async () => {
    const { views, signIn, open, tabs, flow, leaked, click } = await start();
    // The step before the sign-in opens nothing, and the click that agrees
    // opens the tab.
    click("Continue with Google");
    expect(open).not.toHaveBeenCalled();
    click("Agree and continue");
    expect(open).toHaveBeenCalledExactlyOnceWith("about:blank", "_blank");
    expect(tabs[0].opener).toBeNull();

    // As the app's shell does at each change of the homes.
    await until(() => {
      signIn.followSignIn(views.homes);
      expect(tabs[0].location.href).not.toBe("about:blank");
    });
    const state = flow()?.state;
    const link = state?.kind === "open" ? state.link : "";
    expect(link.length > 0).toBe(true);
    expect(tabs[0].location.href === link).toBe(true);
    expect(leaked(link)).toBe(false);

    // A tab the browser blocked leaves the button, which opens another.
    click("Open the sign-in");
    expect(tabs).toHaveLength(2);
    expect(tabs[1].location.href === link).toBe(true);
    expect(leaked(link)).toBe(false);

    // The fake's user comes back from Google: the flow connected.
    await until(() => expect(flow()?.state.kind).toBe("connected"));
    expect(leaked(link)).toBe(false);
  });

  it("closes the click's tab if the flow ends without a sign-in", {
    timeout: 30_000,
  }, async () => {
    const { views, dispatch, signIn, tabs, flow, cloud, click } = await start();
    click("Continue with Google");
    click("Agree and continue");
    // The homes from before the click show the flow it replaced, none.
    signIn.followSignIn(views.homes);
    expect(tabs[0].closed).toBe(false);

    await until(() => {
      signIn.followSignIn(views.homes);
      expect(flow()?.state.kind).toBe("starting");
    });
    dispatch({ kind: "dismiss_connection", home: cloud.id });
    await until(() => expect(flow()).toBeNull());
    signIn.followSignIn(views.homes);
    expect(tabs[0].closed).toBe(true);
  });

  it("closes the click's tab, and says why, if the core refuses it", {
    timeout: 30_000,
  }, async () => {
    const { signIn, tabs, flow, cloud } = await start("connectors_connected");
    const refused = vi.fn();
    const url = "https://me:secret@mcp.example.com/mcp";
    const target = { kind: "address", url, name: null } as const;
    signIn.connectConnector(cloud.id, target, null, refused);
    expect(tabs).toHaveLength(1);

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
    const { views, signIn, open, tabs, flow, click } = await start(
      "connection_flow_open",
    );
    await until(() => expect(flow()?.state.kind).toBe("open"));
    signIn.followSignIn(views.homes);
    expect(open).not.toHaveBeenCalled();

    click("Open the sign-in");
    const state = flow()?.state;
    const link = state?.kind === "open" ? state.link : "";
    expect(tabs).toHaveLength(1);
    expect(tabs[0].location.href === link).toBe(true);
  });
});
