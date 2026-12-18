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
      return `On ${home.name}, the agent runs programs in a sandbox.`;
    case "off": {
      const { why, asks } = sandbox;
      const runs = `On ${home.name}, the agent runs programs`;
      const reason = `Reason: ${closed(why)}`;
      if (!asks.length) return `${runs} without a sandbox. ${reason}`;
      return (
        `${runs} without a sandbox, so it asks before each use of ` +
        `${listed(asks)}. ${reason}`
      );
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
          `On ${name}, the agent runs programs without a sandbox, so it ` +
            `still asks before each use of ${listed(sandbox.asks)}.`,
        ]
      : [],
  );
}

/** `why` trimmed, ending in a full stop unless it has a mark of its own. */
function closed(why: string): string {
  const trimmed = why.trim();
  return /[.!?]$/.test(trimmed) ? trimmed : `${trimmed}.`;
}
