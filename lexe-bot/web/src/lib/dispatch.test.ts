// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from "vitest";
import type { Client } from "../../wasm/lexe_bot_wasm.js";
import { connect, dispatch } from "./views.svelte";

afterEach(() => {
  vi.restoreAllMocks();
});

it("logs a refused intent by its kind, which keeps a password out", () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  const refuse = () => {
    throw new Error("Malformed");
  };
  connect({ subscribe() {}, dispatch: refuse } as unknown as Client);
  const password = "a made-up password";
  dispatch({ kind: "delete_account", password });
  expect(error).toHaveBeenCalledOnce();
  const logged = JSON.stringify(error.mock.calls[0].map(String));
  expect(logged).toContain("delete_account");
  expect(logged).not.toContain(password);
});

it("logs a refused search by its kind alone, which keeps its query out", () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  const query = "a made-up query";
  const refuse = () => {
    throw new Error(`invalid type: string "${query}"`);
  };
  connect({ subscribe() {}, dispatch: refuse } as unknown as Client);
  dispatch({ kind: "search", query });
  expect(error).toHaveBeenCalledOnce();
  const logged = JSON.stringify(error.mock.calls[0].map(String));
  expect(logged).toContain("search");
  expect(logged).not.toContain(query);
});
