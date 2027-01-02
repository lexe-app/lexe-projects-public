/**
 * The whole app on the fake client in a test, at an address, and its
 * controls, none of them hidden. For tests in happy-dom that mock `makeClient`
 * never to resolve, so that the fake is the client, and that call
 * `vi.resetModules()` before each, so that Svelte and the app come afresh.
 */

import { afterEach, expect, vi } from "vitest";
import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";
import { fillField } from "./box";
import { startFake } from "./fake";
import { inShown, shownText } from "./shown";

let unmountApp = () => {};
afterEach(() => {
  unmountApp();
  document.body.replaceChildren();
});

export const until = (check: () => void) =>
  vi.waitFor(check, { timeout: 10_000, interval: 5 });

/**
 * Mounts the app on the fake in `scenario`, at `path`, whose history entry has
 * `state`, as a reload keeps it.
 */
export async function startApp(
  scenario: FakeScenario,
  path = "/",
  state: unknown = null,
) {
  history.replaceState(state, "", path);
  const fake = await startFake(scenario);
  const { flushSync, mount, unmount } = await import("svelte");
  const App = (await import("../App.svelte")).default;
  const target = document.body.appendChild(document.createElement("div"));
  const mounted = mount(App, { target });
  unmountApp = () => unmount(mounted);
  flushSync();

  const text = () => shownText(target).replace(/\s+/g, " ");
  const shows = (words: string) =>
    until(() => {
      flushSync();
      expect(text()).toContain(words);
    });
  /** Types `value` in each field `selector` names. */
  const fill = (selector: string, value: string) => {
    const fields = [...target.querySelectorAll(selector)].filter(inShown);
    expect(fields.length).toBeGreaterThan(0);
    for (const field of fields) fillField(field, value);
    flushSync();
  };
  const submit = () => {
    const forms = target.querySelectorAll<HTMLFormElement>("form");
    [...forms].find(inShown)?.requestSubmit();
    flushSync();
  };
  const click = (name: string) => {
    const buttons = target.querySelectorAll<HTMLElement>("button, summary");
    [...buttons]
      .filter(inShown)
      .find((b) => b.textContent?.trim() === name)
      ?.click();
    flushSync();
  };
  /** Unmounts the app, as a reload of its tab does, before it loads again. */
  const unload = () => {
    unmountApp();
    unmountApp = () => {};
    target.remove();
  };
  return {
    ...fake,
    target,
    text,
    shows,
    fill,
    submit,
    click,
    flushSync,
    unload,
  };
}
