// @vitest-environment happy-dom
import { type Component, flushSync } from "svelte";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  SessionView,
  Update,
} from "../../wasm/lexe_bot_wasm.js";
import { render } from "../test/mount.svelte";
import { toasts } from "../ui/toast.svelte";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

// The app, its session set by hand, its intents kept.
let App: Component;
let views: { session: SessionView | null };
let navigate: (path: string, options: { replace: boolean }) => void;
let apply: (update: Update) => void;
const sent: { kind: string }[] = [];
beforeAll(async () => {
  history.replaceState(null, "", "/");
  App = (await import("../App.svelte")).default;
  navigate = (await import("../lib/router.svelte")).navigate;
  const app = await import("../lib/views.svelte");
  views = app.views;
  app.connect({
    subscribe: (to: typeof apply) => {
      apply = to;
    },
    dispatch: (intent: { kind: string }) => sent.push(intent),
  } as unknown as Client);
});
afterEach(() => {
  // The app is still mounted, so it follows the move before its intents go.
  navigate("/", { replace: true });
  flushSync();
  sent.length = 0;
  toasts.splice(0);
});

/** A ready account, which has agreed to send to the AI models or not. */
const ready = (agreed: boolean): SessionView => ({
  kind: "ready",
  account: {
    number: "1234 567 894",
    email: null,
    email_refused: false,
    changing_password: false,
    deletion: null,
    attach: null,
    sync: { state: { kind: "live" }, first_sync: false },
    model_consent: agreed,
  } as AccountView,
});

/** The app at `path`, its account ready and not yet agreed. */
function show(path = "/") {
  navigate(path, { replace: true });
  views.session = ready(false);
  return render(App, {});
}

/** Agrees, as the core shows once it keeps the answer. */
function agreed() {
  views.session = ready(true);
  flushSync();
}

describe("the step before an account's first use on this device", () => {
  it("shows in the account's place, in the app's words", () => {
    const { target, lines, control, text } = show();
    expect(target.querySelector("h1")?.textContent).toBe("Before you start");
    expect(lines()).toEqual(
      expect.arrayContaining([
        "To answer you, your agent sends what you write, your files and " +
          "what it reads to an AI model. The models run in hardware " +
          "enclaves at Tinfoil. Neither Tinfoil nor Lexe can read what is " +
          "sent.",
        "When your agent searches the web, the words of the search go on " +
          "to the search provider Exa, without your identity.",
        "Nothing of yours is used for ads or to train a model.",
      ]),
    );
    expect(control("Terms").parentElement?.textContent).toBe(
      "By continuing you agree to the Terms and the Privacy Policy.",
    );
    control("Agree and continue");
    control("Sign out");
    expect(text()).not.toContain("1234567894");
  });

  it("links to the terms and the privacy policy, each in a new tab", () => {
    const { control } = show();
    const links = ["Terms", "Privacy Policy"].map((name) => {
      const link = control(name) as HTMLAnchorElement;
      return [link.href, link.target, link.rel];
    });
    expect(links).toEqual([
      ["https://lexe.bot/terms", "_blank", "noreferrer"],
      ["https://lexe.bot/privacy", "_blank", "noreferrer"],
    ]);
  });

  it("asks the core to keep the agreement, then gives way", () => {
    const { click, text } = show();
    click("Agree and continue");
    expect(sent).toEqual([{ kind: "consent_to_models" }]);
    agreed();
    expect(text()).not.toContain("Before you start");
    expect(text()).toContain("1234567894");
  });

  it("asks before it signs out, as Settings does", async () => {
    const { click } = show();
    click("Sign out");
    const dialog = document.querySelector("dialog")!;
    expect(dialog.querySelector("h2")?.textContent).toBe(
      "Sign out of this device?",
    );
    expect(sent).toEqual([]);
    const confirm = [...dialog.querySelectorAll("button")].find(
      (button) => button.textContent?.trim() === "Sign out",
    );
    confirm?.click();
    await vi.waitFor(() => expect(sent).toEqual([{ kind: "sign_out" }]));
  });

  it("shows why the core couldn't keep the agreement, and stays", () => {
    const { click, text } = show();
    click("Agree and continue");
    const error = { kind: "other", message: "Couldn't save it." } as const;
    apply({ kind: "error", error });
    flushSync();
    expect(text()).toContain("Couldn't save it.");
    expect(text()).toContain("Before you start");
  });

  it("isn't asked of an account that agreed", () => {
    views.session = ready(true);
    const { text } = render(App, {});
    expect(text()).toContain("1234567894");
    expect(text()).not.toContain("Before you start");
  });
});

describe("what a link asks of the account, until it agrees", () => {
  it("opens a chat's page's chat after", () => {
    const chat = "ab".repeat(16);
    show(`/chat/${chat}`);
    expect(sent).toEqual([]);
    agreed();
    expect(sent).toContainEqual({ kind: "open_chat", chat });
  });

  it("opens a computer's link after", () => {
    show("/add#a-secret");
    expect(location.hash).toBe("");
    expect(sent).toEqual([]);
    agreed();
    expect(sent).toContainEqual({ kind: "open_attach", link: "a-secret" });
  });

  it("takes a wallet's return after, then shows Credits", () => {
    show("/connect/nwc/return?flow=fake-1");
    expect(sent).toEqual([]);
    agreed();
    expect(sent).toContainEqual({
      kind: "wallet_returned",
      query: "?flow=fake-1",
    });
    expect(location.pathname).toBe("/credits");
  });

  it("names none of its pages in the tab's title", () => {
    show("/settings");
    expect(document.title).toBe("lexe.bot");
    agreed();
    expect(document.title).toBe("Settings · lexe.bot");
  });
});
