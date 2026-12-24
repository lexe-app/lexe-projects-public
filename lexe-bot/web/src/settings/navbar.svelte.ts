/** Settings' navbar, for what goes by whether it shows. */
export const navbar = $state<{
  /** Null until it is measured, and while Settings isn't open. */
  shows: boolean | null;
}>({ shows: null });
