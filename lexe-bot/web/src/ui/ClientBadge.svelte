<script lang="ts">
import { CLIENT_LABELS, clientKind } from "../lib/client";

/** Which client the page runs, unless it is production's. */
const label = CLIENT_LABELS[clientKind];
</script>

{#if label}
  <p class="client-badge" title="Which servers this page talks to">
    <span class="dot" aria-hidden="true"></span>
    {label}
  </p>
{/if}

<style>
  .client-badge {
    display: inline-flex;
    align-self: flex-start;
    gap: var(--space-2);
    align-items: center;
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-pill);
    background: var(--info-soft);
    color: var(--text-2);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }
</style>
