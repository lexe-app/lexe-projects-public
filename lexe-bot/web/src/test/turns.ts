/** The real timer, taken on import, before a test fakes the timers. */
const timeout = setTimeout;

/**
 * Runs `n` turns of the event loop, even under fake timers: time for
 * messages between pages, as on a `BroadcastChannel`, to arrive.
 */
export async function turns(n = 10): Promise<void> {
  for (let i = 0; i < n; i++) await new Promise((r) => timeout(r, 0));
}
