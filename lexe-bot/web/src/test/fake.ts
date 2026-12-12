/**
 * The fake client in a test, wired to the app's views as `App.svelte` wires
 * it, to drive a state on the fake and check what the page makes of it. For
 * tests in happy-dom, after `vi.resetModules()`, so that each starts afresh.
 */

import type { FakeScenario } from "../../wasm/lexe_bot_wasm.js";

// Node's, which the app's types leave out. Tests run in `lexe-bot/web`.
const fs = "node:fs";
const { readFileSync } = await import(/* @vite-ignore */ fs);
const wasm = readFileSync("wasm/lexe_bot_wasm_bg.wasm");

/** Starts the fake in `scenario`; the views and dispatch it drives. */
export async function startFake(scenario: FakeScenario) {
  // happy-dom's Web Locks never grant the lease; without them, as in Node,
  // the fake gives one to each client.
  Object.defineProperty(navigator, "locks", { value: undefined });
  const bindings = await import("../../wasm/lexe_bot_wasm.js");
  bindings.initSync({ module: wasm });
  const app = await import("../lib/views.svelte");
  app.connect(bindings.Client.fakeForTests(scenario));
  return { views: app.views, dispatch: app.dispatch };
}
