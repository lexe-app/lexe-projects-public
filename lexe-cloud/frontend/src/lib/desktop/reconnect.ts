/**
 * Opening a desktop again by itself after its connection dropped, as when
 * the control plane restarts for a deploy: a few attempts over about half a
 * minute, each the whole Open path.
 */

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
