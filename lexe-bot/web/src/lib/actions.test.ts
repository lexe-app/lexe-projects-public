// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type {
  AccountView,
  Client,
  DepositView,
  SessionView,
  SettingsView,
} from "../../wasm/lexe_bot_wasm.js";
import { verificationView } from "../test/verification";
import { deleteChat, signOut } from "./actions";
import { connect, erasesDeleted, erasesEntries, views } from "./views.svelte";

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
  views.session = null;
  views.settings = null;
  confirmDialog.mockClear();
});

function settings(deposit: DepositView): SettingsView {
  return {
    model: null,
    model_fixed: false,
    new_chat_model: null,
    mode: "ask",
    send: {
      mode: "ask",
      label: "",
      detail: "",
      mail: "",
      confirm: { title: "", body: "", action: "" },
    },
    memory: true,
    about: {
      name: null,
      max_name_chars: 60,
      tz: null,
      name_changed: null,
      tz_changed: null,
    },
    deposit,
    earlier_deposits: [],
    verification: verificationView(),
    version: "lexe.bot 0.1.2",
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
      `${back} lexe.cloud holds Cloud's key until Jan 2, 2027, so your ` +
        "routines keep running. To stop your routines, turn the routines " +
        "off first.",
    );
  });

  it("says only how to sign back in otherwise", async () => {
    // Not while the key isn't held yet, or no settings were read.
    expect(await body(settings({ kind: "working" }))).toBe(back);
    expect(await body(null)).toBe(back);
  });
});

describe("deleting a chat", () => {
  const goes =
    "The chat is removed from all your devices. What the agent did stays done.";
  const ready = (erases: boolean): SessionView => ({
    kind: "ready",
    account: { erases } as AccountView,
  });

  /** What the delete dialog says, with `session`. */
  async function deleteBody(session: SessionView | null) {
    views.session = session;
    await deleteChat({ id: "ab".repeat(16), title: "Plan the trip" });
    return confirmDialog.mock.lastCall?.[0].body;
  }

  it("says the chat is erased only while lexe.bot erases deleted chats", async () => {
    expect(await deleteBody(ready(true))).toBe(
      "The chat is erased from all your devices and from lexe.bot's " +
        "server, and can't be undone. What the agent did stays done.",
    );
    expect(await deleteBody(ready(false))).toBe(goes);
  });

  it("says it isn't erased until the account is open", async () => {
    expect(await deleteBody(null)).toBe(goes);
    const locked: SessionView = {
      kind: "locked",
      account: "1234 567 894",
      error: null,
      keep_unlocked: null,
    };
    expect(await deleteBody(locked)).toBe(goes);
  });
});

describe("whether lexe.bot erases", () => {
  const ready = (erases: boolean, entries: boolean): SessionView => ({
    kind: "ready",
    account: { erases, erases_entries: entries } as AccountView,
  });

  it("tells a memory's notes from other deletes", () => {
    views.session = null;
    expect(erasesEntries()).toBe(false);
    views.session = ready(false, false);
    expect(erasesEntries()).toBe(false);
    views.session = ready(true, false);
    expect(erasesDeleted()).toBe(true);
    expect(erasesEntries()).toBe(false);
    views.session = ready(true, true);
    expect(erasesEntries()).toBe(true);
  });
});
