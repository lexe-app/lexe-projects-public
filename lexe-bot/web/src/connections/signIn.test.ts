// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  ConnectFlowView,
  ConnectState,
  HomeView,
  Update,
} from "../../wasm/lexe_bot_wasm.js";
import * as app from "../lib/views.svelte";
import { connect, connectConnector } from "./signIn";
import { openSignIn } from "./signInTabs";

let update: (update: Update) => void;
const send = vi.fn();
app.connect({
  subscribe(apply: typeof update) {
    update = apply;
  },
  dispatch: send,
} as unknown as Client);

const tabs: { close: () => void; location: { href: string } }[] = [];
const blank = "about:blank";
const starting = { kind: "starting" } as const;
const error = { kind: "other", message: "Refused" } as const;
const target = { kind: "listed", key: "service" } as const;
const service = {
  provider: "unknown" as const,
  grants: [],
  connector: "Service",
};
const open = (id: string) => ({
  kind: "open" as const,
  link: `https://sign-in.invalid/${id}?state=fake%2B1&next=a%2Fb`,
  expires_at: Date.now() / 1000 + 600,
});

function home(
  id: string,
  state?: ConnectState,
  part?: Partial<ConnectFlowView>,
) {
  const flow: ConnectFlowView | null = state
    ? {
        provider: "google",
        grants: ["mail"],
        connector: null,
        pasted: false,
        state,
        ...part,
      }
    : null;
  return { id, connect: { flow } } as HomeView;
}

function show(...homes: HomeView[]) {
  update({ kind: "homes", homes });
}

beforeEach(() => {
  send.mockClear();
  const account = { number: "A" } as AccountView;
  update({ kind: "session", session: { kind: "ready", account } });
  vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue(undefined);
  vi.spyOn(window, "open").mockImplementation(() => {
    const tab = { close: vi.fn(), location: { href: blank } };
    tabs.push(tab);
    return tab as unknown as Window;
  });
  show(home("a"), home("b"));
});
afterEach(() => {
  show();
  tabs.length = 0;
  expect(vi.mocked(navigator.clipboard.writeText).mock.calls.length).toBe(0);
  vi.restoreAllMocks();
});

for (const mode of ["automatic", "manual"] as const) {
  it.each(["a", "b"])(`B ${mode}, %s opens first`, (first) => {
    connect("a", "google", ["mail"], "automatic", vi.fn());
    show(home("a", starting), home("b"));
    connect("b", "google", ["mail"], mode, vi.fn());
    show(home("a", starting), home("b", starting));
    expect(tabs.length).toBe(mode === "manual" ? 1 : 2);
    const a = open("a");
    const b = open("b");
    if (first === "a") {
      show(home("a", a), home("b", starting));
      expect(tabs[0].location.href === a.link).toBe(true);
    } else {
      show(home("a", starting), home("b", b));
      expect(tabs[0].location.href === blank).toBe(true);
      if (mode === "manual") openSignIn("b", b.link);
    }
    show(home("a", a), home("b", b));
    expect(tabs[0].location.href === a.link).toBe(true);
    if (mode === "manual" && first === "a") expect(tabs.length).toBe(1);
    else expect(tabs[1].location.href === b.link).toBe(true);
    for (const tab of tabs) expect(tab.close).not.toHaveBeenCalled();
  });
}

it("keeps B's refusal when A starts and is dismissed", () => {
  const refused = vi.fn();
  connect("a", "google", ["mail"], "automatic", vi.fn());
  connect("b", "google", ["mail"], "manual", refused);
  show(home("a", starting), home("b"));
  app.dispatch({ kind: "dismiss_connection", home: "a" });
  expect(tabs[0].close).toHaveBeenCalledOnce();
  update({ kind: "error", error });
  expect(refused).toHaveBeenCalledExactlyOnceWith(error);
  show(home("a", open("a")), home("b"));
  expect(tabs[0].location.href === blank).toBe(true);
});

it("ignores Starting and Open queued before dismissal", () => {
  connect("a", "google", ["mail"], "automatic", vi.fn());
  app.dispatch({ kind: "dismiss_connection", home: "a" });
  expect(tabs[0].close).toHaveBeenCalledOnce();
  show(home("a", starting));
  show(home("a", open("a")));
  expect(tabs[0].location.href === blank).toBe(true);
});

it("retires a failed dispatch without exposing its error", () => {
  const refused = vi.fn();
  send.mockImplementationOnce(() => {
    throw new Error("private error");
  });
  connect("a", "google", ["mail"], "automatic", refused);
  expect(tabs[0].close).toHaveBeenCalledOnce();
  expect(refused).toHaveBeenCalledExactlyOnceWith({
    kind: "other",
    message: "Something went wrong. Try again.",
  });
});

it("keeps the original tab if an identical approval races Starting", () => {
  const start = () => connect("a", "google", ["mail"], "automatic", vi.fn());
  start();
  start();
  show(home("a", starting));
  start();
  expect(send).toHaveBeenCalledOnce();
  expect(tabs.length).toBe(1);
  // The view hasn't changed, so there's no second Starting.
  show(home("a", open("a")));
  expect(tabs[0].location.href === open("a").link).toBe(true);
  expect(tabs[0].close).not.toHaveBeenCalled();
});

it("never opens a tab for a duplicate of a manual connector launch", () => {
  connectConnector("a", target, null, "manual", vi.fn(), service.connector);
  show(home("a", starting, service));
  connectConnector("a", target, null, "automatic", vi.fn(), service.connector);
  show(home("a", open("a"), service));
  expect(send).toHaveBeenCalledOnce();
  expect(tabs.length).toBe(0);
});

it("ignores a replaced attempt's callback and queued Open", () => {
  const sent = vi.spyOn(app, "dispatch");
  const refused = vi.fn();
  connect("a", "microsoft", ["mail"], "automatic", refused);
  const late = sent.mock.calls[0][1]!;
  connect("a", "google", ["mail"], "automatic", refused);
  expect(tabs[0].close).toHaveBeenCalledOnce();
  late(error);
  // Defensive synthetic case. The old Open arrives without its Starting.
  show(home("a", open("old"), { provider: "microsoft" }));
  expect(tabs[1].location.href === blank).toBe(true);
  show(home("a", starting));
  const accepted = sent.mock.calls[1][1]!;
  accepted(error);
  show(home("a", open("new")));
  expect(refused).not.toHaveBeenCalled();
  expect(tabs[1].location.href === open("new").link).toBe(true);
});

it("retires both waiting and starting tabs on home or account loss", () => {
  connect("a", "google", ["mail"], "automatic", vi.fn());
  connect("b", "google", ["mail"], "automatic", vi.fn());
  show(home("b", starting));
  expect(tabs[0].close).toHaveBeenCalledOnce();
  expect(tabs[1].close).not.toHaveBeenCalled();
  update({ kind: "session", session: { kind: "open_elsewhere", error: null } });
  expect(tabs[1].close).toHaveBeenCalledOnce();
  show(home("a", starting), home("b", open("b")));
  show(home("a", open("a")));
  for (const tab of tabs) expect(tab.location.href === blank).toBe(true);
});

it("drops expired, pasted, malformed and replaced sign-ins", () => {
  const link = open("a");
  for (const next of [
    home("a", { ...link, expires_at: Date.now() / 1000 }),
    home("a", { ...link, link: "invalid" }),
    home("a", link, { pasted: true }),
    home("a", link, { provider: "microsoft" }),
    home("a", link, { grants: ["calendar"] }),
    home("a", { kind: "failed", error }),
    home("a"),
  ]) {
    show(home("a"));
    connect("a", "google", ["mail"], "automatic", vi.fn());
    show(home("a", starting));
    show(next);
    show(home("a", link));
    const tab = tabs.at(-1)!;
    expect(tab.close).toHaveBeenCalledOnce();
    expect(tab.location.href === blank).toBe(true);
  }
});

it("opens only the connector the user approved", () => {
  const name = service.connector;
  for (const connector of ["Other", service.connector]) {
    show(home("a"));
    connectConnector("a", target, null, "automatic", vi.fn(), name);
    show(home("a", starting, service));
    show(home("a", open("a"), { ...service, connector }));
  }
  expect(tabs[0].close).toHaveBeenCalledOnce();
  expect(tabs[0].location.href === blank).toBe(true);
  expect(tabs[1].location.href === open("a").link).toBe(true);
});

it("retires the previous tab for a manual or token retry", () => {
  for (const token of [null, "fake-token"]) {
    show(home("a"));
    connect("a", "google", ["mail"], "automatic", vi.fn());
    const mode = token === null ? "manual" : "automatic";
    connectConnector("a", target, token, mode, vi.fn(), service.connector);
    show(home("a", starting, { ...service, pasted: token !== null }));
    show(home("a", open("a"), service));
  }
  expect(tabs.length).toBe(2);
  for (const tab of tabs) {
    expect(tab.close).toHaveBeenCalledOnce();
    expect(tab.location.href === blank).toBe(true);
  }
});
