import { describe, expect, it } from "vitest";
import type {
  HomeState,
  HomeView,
  SecretChangeView,
  SecretUseView,
} from "../../wasm/lexe_bot_wasm.js";
import { deleteDialog, fieldError, savingWait, usesLine } from "./secrets";

const home = (state: HomeState) => ({ name: "Cloud", state }) as HomeView;

describe("a secret's line", () => {
  it("names each use, with the sites a request may reach", () => {
    const line = (uses: SecretUseView[], sites: string[]) =>
      usesLine({ name: "key", uses, sites });
    expect(line(["request"], ["api.a.com"])).toBe("In requests to api.a.com");
    expect(line(["request", "program"], ["a.com", "b.com", "c.com"])).toBe(
      "In requests to a.com, b.com and c.com and programs on the computer",
    );
    expect(line(["program", "unknown"], [])).toBe(
      "In programs on the computer",
    );
    expect(line(["unknown"], [])).toBe("In a use this version doesn't know");
  });
});

describe("a change's refusal", () => {
  const failed = (field: "name" | null, deleting = false) =>
    ({
      name: "key",
      deleting,
      state: { kind: "failed", field, why: "Not so" },
    }) as SecretChangeView;

  it("shows by its field alone", () => {
    expect(fieldError(failed("name"), "name")).toBe("Not so");
    expect(fieldError(failed("name"), "value")).toBeNull();
    expect(fieldError(failed(null), null)).toBe("Not so");
    expect(fieldError(failed(null), "name")).toBeNull();
    const saving = { ...failed(null), state: { kind: "saving" } };
    expect(fieldError(saving as SecretChangeView, null)).toBeNull();
    expect(fieldError(null, null)).toBeNull();
  });
});

describe("a change's wait", () => {
  it("is nothing once the home is up, and else what it waits for", () => {
    expect(savingWait(home({ kind: "online" } as HomeState), null)).toBeNull();
    expect(savingWait(home({ kind: "asleep" }), null)).toBe(
      "Cloud is asleep. It saves the change once it wakes.",
    );
    expect(savingWait(home({ kind: "waking" } as HomeState), null)).toBe(
      "Cloud is waking. It saves the change once it's up.",
    );
    expect(savingWait(home({ kind: "connecting" }), null)).toBe(
      "Connecting to Cloud…",
    );
  });
});

describe("a delete's question", () => {
  it("names the secret and what it ends", () => {
    expect(deleteDialog(home({ kind: "asleep" }), "stripe-key")).toEqual({
      title: "Delete stripe-key?",
      body:
        "Cloud forgets its value, and your agent can no longer use it. A " +
        "request or a program that needs it then fails.",
      confirmLabel: "Delete",
    });
  });
});
