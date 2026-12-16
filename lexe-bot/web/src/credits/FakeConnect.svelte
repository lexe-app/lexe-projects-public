<script lang="ts">
import { endConnect } from "../lib/client";

/**
 * In the fake's scenario `connect_waits`, how the open flow ends, as the
 * wallet's user would end it: at the top of the window, outside the design.
 */
</script>

{#if endConnect}
  <div class="callout fake-connect" role="note">
    <p>Demo: what happens in the wallet?</p>
    <div class="ends">
      <button
        type="button"
        class="secondary sm"
        onclick={() => endConnect?.("approve")}
      >
        Approve
      </button>
      <button
        type="button"
        class="secondary sm"
        onclick={() => endConnect?.("refuse")}
      >
        Refuse
      </button>
      <button
        type="button"
        class="secondary sm"
        onclick={() => endConnect?.("expire")}
      >
        Time out
      </button>
    </div>
  </div>
{/if}

<style>
  .fake-connect {
    position: fixed;
    z-index: 1;
    top: var(--space-2);
    right: var(--space-2);
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    align-items: center;
    max-width: calc(100% - 2 * var(--space-2));
    border: 1px solid var(--border);
    background: var(--surface);
  }

  .ends {
    display: flex;
    gap: var(--space-2);
  }
</style>
