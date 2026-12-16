<script lang="ts">
import { tick } from "svelte";
import type { HostCheckView } from "../../wasm/lexe_bot_wasm.js";
import { now } from "../lib/clock.svelte";
import { followLink } from "../lib/router.svelte";
import { verifiedText } from "./verification";

/**
 * The verified line: the cloud home's last check by this device, a link to
 * Settings' Verification, where the facts are.
 */
let {
  check,
  short = false,
  onnavigate,
}: {
  /** The cloud home's last check, which `verifiedShown`. */
  check: HostCheckView;
  /** Without by whom, for a narrow row. */
  short?: boolean;
  /** Called once the link is followed, to close the drawer. */
  onnavigate?: () => void;
} = $props();

const failed = $derived(!!check.failed);
const text = $derived(verifiedText(check, now, short));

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

<a
  class={["verified", failed && "failed"]}
  href="/settings"
  aria-label="{text}. See what was checked."
  onclick={open}
>
  <span class="mark" aria-hidden="true">{failed ? "✗" : "✓"}</span>
  <span class="text">{text}</span>
</a>

<style>
  .verified {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
    max-width: 100%;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    line-height: 1.35;
    text-decoration: none;
  }

  .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .verified:hover .text {
    text-decoration: underline;
  }

  .verified.failed {
    color: var(--bad);
  }

  .mark {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 1rem;
    height: 1rem;
    border-radius: 50%;
    background: var(--ok-soft);
    color: var(--ok-text);
    font-size: 0.625rem;
    font-weight: var(--fw-strong);
  }

  .failed .mark {
    background: var(--bad-soft);
    color: var(--bad);
  }
</style>
