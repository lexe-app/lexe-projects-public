import { describe, expect, it } from "vitest";
import type { HomeView, SandboxView } from "../../wasm/lexe_bot_wasm.js";
import { sandboxLine, stillAsking } from "./sandbox";

function home(sandbox: SandboxView | null, name = "Work laptop"): HomeView {
  return {
    id: name,
    name,
    kind: sandbox ? "machine" : "cloud",
    state: { kind: "online", computer: "ready" },
    selected: false,
    disk: null,
    deletion: null,
    sandbox,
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

const off = (why: string, asks = ["shell", "search"]): SandboxView => ({
  kind: "off",
  why,
  asks,
});

describe("sandboxLine", () => {
  it("says a sandbox in force", () => {
    expect(sandboxLine(home({ kind: "in_force" }))).toBe(
      "On Work laptop, the agent runs programs in a sandbox.",
    );
  });

  it("says why there is none, and which tools ask", () => {
    const runs = "On Work laptop, the agent runs programs without a sandbox";
    const why = "bubblewrap (bwrap) isn't installed";
    expect(sandboxLine(home(off(why)))).toBe(
      `${runs}, so it asks before each use of shell and search. ` +
        "Reason: bubblewrap (bwrap) isn't installed.",
    );
    // A reason keeps the mark it ends with.
    expect(sandboxLine(home(off(" sandbox-exec fails: denied. ")))).toBe(
      `${runs}, so it asks before each use of shell and search. ` +
        "Reason: sandbox-exec fails: denied.",
    );
    expect(sandboxLine(home(off("denied!", ["shell"])))).toBe(
      `${runs}, so it asks before each use of shell. Reason: denied!`,
    );
    expect(sandboxLine(home(off("none", ["a", "b", "c"])))).toBe(
      `${runs}, so it asks before each use of a, b and c. Reason: none.`,
    );
    expect(sandboxLine(home(off("none.", [])))).toBe(`${runs}. Reason: none.`);
  });

  it("says nothing it can't vouch for", () => {
    expect(sandboxLine(home({ kind: "unknown" }))).toBeNull();
    expect(sandboxLine(home(null, "Cloud"))).toBeNull();
  });
});

describe("stillAsking", () => {
  it("names each machine home whose tools still ask", () => {
    const homes = [
      home(null, "Cloud"),
      home({ kind: "in_force" }, "Desk"),
      home(off("none"), "Work laptop"),
      home({ kind: "unknown" }, "Old box"),
    ];
    expect(stillAsking(homes)).toEqual([
      "On Work laptop, the agent runs programs without a sandbox, so it " +
        "still asks before each use of shell and search.",
    ]);
    expect(stillAsking([home({ kind: "in_force" })])).toEqual([]);
    expect(stillAsking([home(off("none", ["shell"]))])).toEqual([
      "On Work laptop, the agent runs programs without a sandbox, so it " +
        "still asks before each use of shell.",
    ]);
  });
});
