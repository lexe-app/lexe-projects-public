/**
 * What a machine home's sandbox means for the agent's programs there: in
 * force, they run walled off; off, the tools that run programs ask for
 * approval every time, whatever the mode. No tool is refused.
 */

import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { listed } from "../lib/format";

/**
 * The line under a machine home's row; none for the cloud home, or for a
 * machine home that hasn't said, or says what this version doesn't know.
 */
export function sandboxLine(home: HomeView): string | null {
  const sandbox = home.sandbox;
  switch (sandbox?.kind) {
    case "in_force":
      return "Programs the agent runs here are sandboxed.";
    case "off": {
      const { why, asks } = sandbox;
      const none = `No sandbox here (${bare(why)})`;
      if (!asks.length) return `${none}.`;
      return `${none}, so ${listed(asks)} ${ask(asks)} every time.`;
    }
    default:
      return null;
  }
}

/**
 * Under "Go ahead without asking", while it is chosen: a line for each
 * machine home whose sandbox is off, where its tools still ask.
 */
export function stillAsking(homes: readonly HomeView[]): string[] {
  return homes.flatMap(({ name, sandbox }) =>
    sandbox?.kind === "off" && sandbox.asks.length
      ? [
          `On ${name}, ${listed(sandbox.asks)} still ${ask(sandbox.asks)}: ` +
            "it has no sandbox.",
        ]
      : [],
  );
}

/** The verb for `tools`, one or more. */
function ask(tools: readonly string[]): string {
  return tools.length === 1 ? "asks" : "ask";
}

/** `why` as it comes, trimmed, without a full stop of its own to end it. */
function bare(why: string): string {
  return why.trim().replace(/\.$/, "");
}
