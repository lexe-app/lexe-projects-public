<script lang="ts">
import { tick } from "svelte";
import { followLink } from "../lib/router.svelte";
import { HOST_FAILED } from "./verification";

/**
 * The line that says Cloud's server failed this device's last check: a link
 * to Settings' Verification, which says why.
 */
let {
  onnavigate,
}: {
  /** Called once the link is followed, to close the drawer. */
  onnavigate?: () => void;
} = $props();

/**
 * Follows the link, and brings Settings' Verification to the top of the page,
 * as its nav does. A focus alone would scroll only its heading into view.
 */
async function open(e: MouseEvent) {
  if (!followLink(e, "/settings")) return;
  onnavigate?.();
  await tick();
  const heading = document.getElementById("verification-title");
  heading?.closest("section")?.scrollIntoView();
  heading?.focus({ preventScroll: true });
}
</script>

<a class="host-failed" href="/settings" onclick={open}>
  <span class="mark" aria-hidden="true">✗</span>
  <span>{HOST_FAILED}. <span class="why">See why</span></span>
</a>

<style>
  .host-failed {
    display: inline-flex;
    gap: var(--space-2);
    align-items: baseline;
    max-width: 100%;
    color: var(--bad);
    font-size: var(--fs-xs);
    line-height: 1.35;
    text-decoration: none;
  }

  .why {
    text-decoration: underline;
  }

  .mark {
    display: inline-flex;
    flex: none;
    align-self: center;
    align-items: center;
    justify-content: center;
    width: 1rem;
    height: 1rem;
    border-radius: 50%;
    background: var(--bad-soft);
    font-size: 0.625rem;
    font-weight: var(--fw-strong);
  }
</style>
