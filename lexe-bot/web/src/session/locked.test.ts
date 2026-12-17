// @vitest-environment happy-dom
import { type Component, flushSync } from "svelte";
import { beforeAll, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import LiveView from "../chat/LiveView.svelte";
import DesktopView from "../desktop/DesktopView.svelte";
import { render } from "../test/mount.svelte";

const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
  checkPassword: () => null,
}));

// The app, its session set by hand.
let App: Component;
let views: { session: SessionView | null };
beforeAll(async () => {
  history.replaceState(null, "", "/");
  App = (await import("../App.svelte")).default;
  const app = await import("../lib/views.svelte");
  views = app.views;
  app.connect({ subscribe() {}, dispatch() {} } as unknown as Client);
});

const READY = {
  kind: "ready",
  account: {
    number: "1234 567 894",
    email: null,
    email_refused: false,
    changing_password: false,
    deletion: null,
    sync: { state: { kind: "live" } },
    file_cache: "mb100",
    model_consent: true,
  } as AccountView,
} as SessionView;

const LOCKED: SessionView = {
  kind: "locked",
  account: "1234 567 894",
  error: null,
  keep_unlocked: true,
};

/** A view of the client's that tells nothing. */
const quiet = {
  next: () => new Promise(() => {}),
  setHidden() {},
  resize() {},
  close() {},
  free() {},
};

/** The dialogs over the page, each on a view that tells nothing. */
const DIALOGS = {
  desktop: () =>
    render(DesktopView, {
      home: "cloud",
      open: async () => quiet as never,
      onclose: () => {},
    }),
  live: () =>
    render(LiveView, {
      chat: "c",
      home: "cloud",
      open: async () => quiet as never,
      onclose: () => {},
    }),
};

describe("the unlock form", () => {
  for (const [name, open] of Object.entries(DIALOGS)) {
    it(`takes the focus from the ${name} view, closed by the lock`, async () => {
      views.session = READY;
      const page = render(App, {});
      const dialog = open().target.querySelector("dialog")!;
      await new Promise((resolve) => setTimeout(resolve, 0));
      // happy-dom's modal dialog leaves the page as it was, so the test makes
      // it inert, as a browser's does until the dialog closes.
      page.target.setAttribute("inert", "");
      dialog.addEventListener("close", () =>
        page.target.removeAttribute("inert"),
      );

      views.session = LOCKED;
      flushSync();
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(dialog.open).toBe(false);
      const password = page.target.querySelector(
        "input[autocomplete=current-password]",
      );
      expect(password).not.toBeNull();
      expect(document.activeElement).toBe(password);
    });
  }
});
