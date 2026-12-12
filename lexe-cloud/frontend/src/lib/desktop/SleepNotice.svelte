<script lang="ts">
import type { Timestamp } from "../api";
import { sleepNotice } from "./deadline";

/**
 * The notice of the desktop's deadline to sleep, `sleeps_at`, if it has one:
 * an alert within ten minutes of it.
 */
let { sleepsAt }: { sleepsAt: Timestamp | undefined } = $props();

/** How often the clock moves, for the notice to become an alert. */
const CLOCK_MS = 15_000;

/** Unix seconds. */
let now = $state(Date.now() / 1000);
const notice = $derived(sleepNotice(sleepsAt, now));

// The clock runs while there is a deadline, from when there is one.
$effect(() => {
  if (sleepsAt === undefined) return;
  const tick = () => (now = Date.now() / 1000);
  tick();
  const timer = setInterval(tick, CLOCK_MS);
  return () => clearInterval(timer);
});
</script>

<!-- Its own element once it is an alert, so that it is announced. -->
{#if notice?.soon}
  <p class="notice" role="alert">{notice.text}</p>
{:else if notice}
  <p class="notice">{notice.text}</p>
{/if}
