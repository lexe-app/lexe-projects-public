/**
 * Opening a desktop again by itself after its connection dropped, as when
 * the control plane restarts for a deploy: a few attempts over about half a
 * minute, each the whole Open path.
 */

import type { Desktop } from "../api";
import type { Wake } from "./desktop";

/** The wait before each attempt: 30 seconds in all. */
export const RECONNECT_DELAYS_MS: readonly number[] = [
  1_000, 2_000, 4_000, 8_000, 15_000,
];

/**
 * What an attempt came to: the desktop opened, it can't open by itself (as
 * once it fell asleep), or it may yet.
 */
export type Attempt = "opened" | "stop" | "retry";

/**
 * Makes `attempt` after each of `delaysMs` in turn, until the desktop opens
 * or there is no point. Whether it opened.
 */
export async function reconnect(
  attempt: () => Promise<Attempt>,
  delaysMs: readonly number[] = RECONNECT_DELAYS_MS,
  wait: (ms: number) => Promise<void> = sleep,
): Promise<boolean> {
  for (const ms of delaysMs) {
    await wait(ms);
    const outcome = await attempt();
    if (outcome !== "retry") return outcome === "opened";
  }
  return false;
}

export function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function sameWake(a: Wake | null, b: Wake): boolean {
  return (
    a !== null &&
    a.owner === b.owner &&
    a.container_id === b.container_id &&
    a.instance_id === b.instance_id &&
    a.data_disk_id === b.data_disk_id
  );
}

/** A sleeping desktop loses its placement. Keep the idle explanation
 * only for the same account and desktop as the channel that dropped. */
export function idleSleep(
  wake: Wake,
  owner: string | undefined,
  desktop: Desktop | null | undefined,
): boolean {
  return (
    (desktop?.state === "sleeping" || desktop?.state === "asleep") &&
    owner === wake.owner &&
    desktop.instance_id === wake.instance_id &&
    desktop.data_disk_id === wake.data_disk_id &&
    (!desktop.placement || desktop.placement.tenant_id === wake.container_id)
  );
}

/** A delayed retry belongs to the channel that dropped. A new wake
 * needs an explicit Open, even if it appeared while refreshing. */
export async function retryWake(
  wake: Wake,
  current: () => Wake | null,
  refresh: () => Promise<void>,
  open: (wake: Wake) => Promise<boolean>,
): Promise<Attempt> {
  if (!sameWake(current(), wake)) return "stop";
  try {
    await refresh();
  } catch {
    return sameWake(current(), wake) ? "retry" : "stop";
  }
  if (!sameWake(current(), wake)) return "stop";
  return (await open(wake)) ? "opened" : "retry";
}
