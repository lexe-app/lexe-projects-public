import { SvelteMap } from "svelte/reactivity";

/**
 * Which of the open chat's collapsible blocks the user opened or closed, and
 * whose long lines they wrapped, by key, so that a block keeps its state as it
 * scrolls out of the list and back.
 */
export const expanded = new SvelteMap<string, boolean>();
