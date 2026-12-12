// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  Client,
  DepositView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { verificationView } from "../test/verification";
import { signOut } from "./actions";
import { connect, views } from "./views.svelte";

const confirmDialog = vi.hoisted(() =>
  vi.fn(
    async (_: { title: string; body?: string; confirmLabel: string }) => false,
  ),
);
vi.mock("../ui/confirm", () => ({ confirmDialog }));

connect({ subscribe() {}, dispatch() {} } as unknown as Client);
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(Date.UTC(2026, 11, 3, 12));
});
afterEach(() => {
  vi.useRealTimers();
  views.settings = null;
  confirmDialog.mockClear();
});

function settings(deposit: DepositView): SettingsView {
  return {
    model: null,
    mode: "ask",
    send: {
      mode: "ask",
      label: "",
      detail: "",
      confirm: { title: "", body: "", action: "" },
    },
    memory: true,
    deposit,
    earlier_deposits: [],
    verification: verificationView(),
  };
}

/** What the sign-out dialog says, with `settings`. */
async function body(settings: SettingsView | null) {
  views.settings = settings;
  await signOut(null);
  return confirmDialog.mock.lastCall?.[0].body;
}

describe("signing out", () => {
  const back = "To sign back in, you'll need your account number and password.";
  // Jan 2, 2027, at noon UTC, in unix seconds.
  const kept = { kind: "kept", expires_at: Date.UTC(2027, 0, 2, 12) / 1000 };

  it("says the routines keep running while lexe.cloud holds the key", async () => {
    expect(await body(settings(kept as DepositView))).toBe(
      `${back} Your routines keep running: lexe.cloud holds your cloud ` +
        "home's key until Jan 2, 2027. To stop them, turn your routines " +
        "off first.",
    );
  });

  it("says only how to sign back in otherwise", async () => {
    // Not while the key isn't held yet, or no settings were read.
    expect(await body(settings({ kind: "working" }))).toBe(back);
    expect(await body(null)).toBe(back);
  });
});
