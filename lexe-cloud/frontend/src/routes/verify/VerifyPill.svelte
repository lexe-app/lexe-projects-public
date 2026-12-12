<script lang="ts">
import { onMount } from "svelte";
import Link from "../../lib/Link.svelte";
import { HOST_KINDS } from "../../lib/verify/api";
import { checkHost, type Overall, overall } from "../../lib/verify/checks";

/**
 * The homepage's pill: `/verify`'s check of a host of each kind, made by
 * this browser as the page opens, and once it ends, a link to the page.
 * Empty until the app mounts, so absent without JavaScript, but its room is
 * there from the first paint, so the headline below it never moves.
 */

/** Each state's mark, whose shape differs by state, and its words. */
const STATES: Record<Overall, { mark: string; text: string }> = {
  checking: { mark: "", text: "Checking this site's hosts…" },
  trusted: { mark: "✓", text: "Verified by your browser just now" },
  untrusted: { mark: "✗", text: "A host failed a check" },
  unchecked: { mark: "–", text: "Couldn't check the hosts just now" },
  partial: { mark: "–", text: "Couldn't check the hosts just now" },
  fake: { mark: "!", text: "This server's hosts give fake evidence" },
};

let shown = $state<Overall | null>(null);

/** Checks a host of each kind for a fresh nonce, as `/verify` does. */
async function check() {
  shown = overall(await Promise.all(HOST_KINDS.map(checkHost)));
}

onMount(() => {
  shown = "checking";
  // Once the page's own files have loaded, so that the verifier's download
  // doesn't slow them.
  if (document.readyState === "complete") {
    void check();
    return;
  }
  window.addEventListener("load", check, { once: true });
  return () => window.removeEventListener("load", check);
});
</script>

{#snippet status(state: Overall)}
  <span class="mark" aria-hidden="true">{STATES[state].mark}</span>
  <span>{STATES[state].text}</span>
{/snippet}

<div class="verify-pill" role="status">
  {#if shown === "checking"}
    <span class="badge checking">{@render status(shown)}</span>
  {:else if shown}
    <Link href="/verify" class="badge {shown}">
      {@render status(shown)}
      <span class="more">See what was checked</span>
    </Link>
  {/if}
</div>

<style>
  /* The pill's room, kept from the first paint: a row, or on a narrow
   * screen two. */
  .verify-pill {
    min-height: calc(1.75rem + 2px);
    margin-bottom: 1.25rem;
    font-size: 0.875rem;
  }

  /* A secondary button's border, and once a link, its hover; `Link`
   * renders the link, hence `:global`. The corners are half a row's
   * height, so one row is round at each end. */
  .verify-pill :global(.badge) {
    display: inline-grid;
    grid-auto-flow: column;
    align-items: center;
    column-gap: 0.5rem;
    padding: 0.25rem 0.75rem 0.25rem 0.25rem;
    border: 1px solid var(--lx-clear-b-300);
    border-radius: calc(0.875rem + 1px);
    color: var(--lx-foreground);
    line-height: 1.25rem;
    text-decoration: none;
  }

  .verify-pill :global(a.badge:hover) {
    background: var(--lx-clear-b-50);
  }

  .more {
    margin-inline-start: 0.25rem;
    color: var(--lx-accent);
    text-decoration: underline;
  }

  /* On a narrow screen, the link's words below the status's. */
  @media (max-width: 36rem) {
    .verify-pill {
      min-height: calc(3rem + 2px);
    }

    .verify-pill :global(.badge) {
      grid-auto-flow: row;
      grid-template-columns: auto auto;
    }

    .more {
      grid-column: 2;
      margin-inline-start: 0;
    }
  }

  .mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 1.25rem;
    height: 1.25rem;
    border-radius: 50%;
    background: var(--lx-clear-b-50);
    color: var(--lx-fg-tertiary);
    font-size: 0.75rem;
    font-weight: 700;
  }

  .verify-pill :global(.trusted .mark) {
    background: var(--lx-money-go-up-secondary);
    color: var(--lx-foreground);
  }

  .verify-pill :global(.untrusted .mark) {
    background: var(--lx-clear-b-100);
    color: var(--lx-error-text);
  }

  /* A quiet ring that turns, or keeps still for those who ask for less
   * motion. */
  .checking .mark {
    width: 0.875rem;
    height: 0.875rem;
    margin: 0.1875rem;
    border: 2px solid var(--lx-clear-b-100);
    border-top-color: var(--lx-fg-tertiary);
    background: none;
    animation: turn 1.2s linear infinite;
  }

  @media (prefers-reduced-motion: reduce) {
    .checking .mark {
      animation: none;
    }
  }

  @keyframes turn {
    to {
      transform: rotate(1turn);
    }
  }
</style>
