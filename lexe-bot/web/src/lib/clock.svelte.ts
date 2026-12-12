import { createSubscriber } from "svelte/reactivity";

/** One timer for the page, ticking each second while anything reads it. */
const ticks = createSubscriber((update) => {
  const timer = setInterval(update, 1_000);
  return () => clearInterval(timer);
});

/**
 * The time (unix ms), read again each second by the template or effect
 * that reads it.
 */
export function now(): number {
  ticks();
  return Date.now();
}
