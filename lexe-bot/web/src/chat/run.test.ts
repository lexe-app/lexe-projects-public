import { describe, expect, it } from "vitest";
import type { HomeState, HomeView, RunView } from "../../wasm/lexe_bot_wasm.js";
import { creditsView } from "../test/credits";
import { canStop, chatMarker, routineRunWait, SENDING, sendWait } from "./run";

const chat = (run: RunView, pending = false) => ({ run, pending });

function home(state: HomeState): HomeView {
  return {
    id: "h",
    name: "Cloud",
    kind: "cloud",
    state,
    selected: true,
    disk: null,
    deletion: null,
    sandbox: null,
    update: null,
    files_gone_before: null,
    connections: [],
    connectors: [],
    connect: { can: null, flow: null, listed: null },
    new_chat: { kind: "plain", suggestions: [] },
    files: {
      folder: null,
      file: null,
      changes_files: false,
      has_trash: false,
      trash: null,
    },
    memory: { text: "", entries: [], len: 0, max_len: 8000, changed: null },
    secrets: { kept: [], change: null, sets_uses: false },
    level: null,
    enclave: null,
  };
}

describe("chatMarker", () => {
  it("marks a chat that waits for you, in the spinner's place", () => {
    expect(chatMarker(chat("waiting_approval"))).toBe("you");
    expect(chatMarker(chat("thinking"))).toBe("working");
    expect(chatMarker(chat("waking"))).toBe("working");
    expect(chatMarker(chat("idle"))).toBeNull();
    // Its home not yet taking it comes first.
    expect(chatMarker(chat("waiting_approval", true))).toBe("pending");
    // But a halted home takes it only once the user starts it over.
    expect(chatMarker(chat("halted", true))).toBe("you");
    expect(chatMarker(chat("halted"))).toBe("you");
  });

  it("marks a stop on its way to the home as work, though it waits", () => {
    expect(chatMarker(chat("stopping"))).toBe("working");
    expect(chatMarker(chat("stopping", true))).toBe("working");
  });
});

describe("sendWait", () => {
  const credits = creditsView(null);
  const wait = (state: HomeState, run: RunView = "idle") =>
    sendWait(chat(run, true), home(state), credits, false);
  const error = { kind: "other", message: "No" } as const;

  it("sends to a home that is up, or on its way up", () => {
    expect(wait({ kind: "online", computer: "ready" })).toEqual(SENDING);
    expect(wait({ kind: "connecting" })).toEqual(SENDING);
    expect(wait({ kind: "asleep" })).toEqual(SENDING);
    expect(sendWait(chat("idle", true), undefined, null, false)).toEqual(
      SENDING,
    );
  });

  it("waits for a home that wakes, with a spinner", () => {
    expect(wait({ kind: "waking", step: "placing" })).toEqual({
      label: "Waiting for Cloud to wake",
      busy: true,
    });
  });

  it("waits for a home that nothing is reaching, without one", () => {
    const held = { label: "Waiting for Cloud", busy: false };
    expect(wait({ kind: "failed", error })).toEqual(held);
    expect(wait({ kind: "unreachable", error })).toEqual(held);
    expect(wait({ kind: "offline" })).toEqual(held);
    // Asleep, out of credit, which no wake mends.
    const out = creditsView("used_up");
    const asleep = home({ kind: "asleep" });
    expect(sendWait(chat("idle", true), asleep, out, false)).toEqual(held);
  });

  const online = home({ kind: "online", computer: "ready" });

  it("says it isn't sent while this device doesn't sync", () => {
    expect(sendWait(chat("idle", true), online, credits, true)).toEqual({
      label: "Not sent",
      busy: false,
    });
  });

  it("says nothing by a halted home's notice", () => {
    expect(sendWait(chat("halted", true), online, credits, false)).toBeNull();
  });
});

describe("routineRunWait", () => {
  it("waits for the run, or for the person at its gate", () => {
    expect(routineRunWait("thinking", "Shopper")).toEqual({
      label: "Waits for Shopper's run to finish",
      busy: true,
    });
    expect(routineRunWait("waiting_approval", "Shopper")).toEqual({
      label: "Answer the request above, or stop the run",
      busy: false,
    });
    expect(routineRunWait("stopping", "Shopper")?.label).toBe(
      "Waits for Shopper's run to finish",
    );
    expect(routineRunWait("idle", "Shopper")).toBeNull();
  });
});

describe("canStop", () => {
  const online = home({ kind: "online", computer: "ready" });
  const asleep = home({ kind: "asleep" });

  it("stops a turn its home can hear", () => {
    expect(canStop(chat("thinking"), online)).toBe(true);
    expect(canStop(chat("waiting_approval"), online)).toBe(true);
    expect(canStop(chat("idle"), online)).toBe(false);
  });

  it("has no Stop for a wait whose home isn't online", () => {
    expect(canStop(chat("waiting_approval"), asleep)).toBe(false);
    expect(canStop(chat("waiting_approval"), undefined)).toBe(false);
    // Other runs keep it, as before.
    expect(canStop(chat("waking"), asleep)).toBe(true);
  });

  it("has no Stop for a turn stopping already", () => {
    expect(canStop(chat("queued"), asleep)).toBe(true);
    expect(canStop(chat("stopping"), asleep)).toBe(false);
    expect(canStop(chat("stopping"), online)).toBe(false);
  });
});
