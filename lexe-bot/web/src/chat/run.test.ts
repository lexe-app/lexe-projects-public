import { describe, expect, it } from "vitest";
import type { HomeState, HomeView, RunView } from "../../wasm/lexe_bot_wasm.js";
import { canStop, chatMarker } from "./run";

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
    connect: { can: null, flow: null },
    files: {
      folder: null,
      file: null,
      changes_files: false,
      has_trash: false,
      trash: null,
    },
    memory: { text: "", max_len: 8000, changed: null },
    secrets: { kept: [], change: null, sets_uses: false },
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
});
