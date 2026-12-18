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

const off = (why: string, asks = ["shell", "search"]): SandboxView => ({
  kind: "off",
  why,
  asks,
});

describe("sandboxLine", () => {
  it("says a sandbox in force", () => {
    expect(sandboxLine(home({ kind: "in_force" }))).toBe(
      "Programs the agent runs here are sandboxed.",
    );
  });

  it("says why there is none, and which tools ask", () => {
    const why = "bubblewrap (bwrap) isn't installed";
    expect(sandboxLine(home(off(why)))).toBe(
      "No sandbox here (bubblewrap (bwrap) isn't installed), so shell and " +
        "search ask every time.",
    );
    // A reason's own full stop goes; its other marks stay.
    expect(sandboxLine(home(off(" sandbox-exec fails: denied. ")))).toBe(
      "No sandbox here (sandbox-exec fails: denied), so shell and search " +
        "ask every time.",
    );
    expect(sandboxLine(home(off("denied!", ["shell"])))).toBe(
      "No sandbox here (denied!), so shell asks every time.",
    );
    expect(sandboxLine(home(off("none", ["a", "b", "c"])))).toBe(
      "No sandbox here (none), so a, b and c ask every time.",
    );
    expect(sandboxLine(home(off("none.", [])))).toBe("No sandbox here (none).");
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
      "On Work laptop, shell and search still ask: it has no sandbox.",
    ]);
    expect(stillAsking([home({ kind: "in_force" })])).toEqual([]);
    expect(stillAsking([home(off("none", ["shell"]))])).toEqual([
      "On Work laptop, shell still asks: it has no sandbox.",
    ]);
  });
});
