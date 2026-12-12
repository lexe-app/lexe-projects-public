// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { startFake } from "../test/fake";

// The fake, which the test starts itself, rather than the app's own.
const makeClient = vi.hoisted(() => vi.fn(() => new Promise(() => {})));
vi.mock("../lib/client", async (actual) => ({
  ...(await actual<object>()),
  makeClient,
}));

/** The fake's chat "Weekly report", whose id is the same each run. */
const WEEKLY = "fafafafafafafafafafafafafafa0008";

const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 5 });

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
});

describe("a chat's address", () => {
  it("opens its chat as the app loads, as on a reload", async () => {
    vi.resetModules();
    history.replaceState(null, "", `/chat/${WEEKLY}`);
    const { views } = await startFake("signed_in");
    const { flushSync, mount, unmount } = await import("svelte");
    const App = (await import("../App.svelte")).default;
    const target = document.body.appendChild(document.createElement("div"));
    const app = mount(App, { target });
    unmountApp = () => unmount(app);

    await until(() => {
      flushSync();
      expect(views.chat?.title).toBe("Weekly report");
    });
    expect(location.pathname).toBe(`/chat/${WEEKLY}`);
    const title = target.querySelector(".chat-page h1")?.textContent;
    expect(title?.trim()).toBe("Weekly report");
  });
});
