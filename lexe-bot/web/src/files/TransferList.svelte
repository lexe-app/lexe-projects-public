<script lang="ts">
import Icon from "../ui/Icon.svelte";
import { formatSize } from "./files";
import { answer, cancel, transfers } from "./transfers.svelte";

/**
 * The uploads and downloads under way, waiting or failed: each one's
 * progress and a cancel, an upload's question whether to replace a file of
 * its name, or why it failed.
 */
</script>

{#if transfers.length}
  <ul class="transfers" aria-label="Transfers">
    {#each transfers as transfer (transfer.id)}
      {@const { name, state } = transfer}
      {@const verb = transfer.kind === "upload" ? "Uploading" : "Downloading"}
      <li class="transfer">
        <Icon name={transfer.kind} size={16} />
        <div class="what">
          <span class="name">{name}</span>
          {#if state.kind === "asking"}
            <span class="detail">Replace {name}?</span>
          {:else if state.kind === "failed"}
            <span class="detail bad" role="alert">{state.why}</span>
          {:else if state.kind === "waiting"}
            <span class="detail">Waiting</span>
          {:else}
            <div
              class="bar"
              role="progressbar"
              aria-label="{verb} {name}"
              aria-valuemin={0}
              aria-valuemax={transfer.size}
              aria-valuenow={transfer.done}
            >
              <span
                style:width="{(transfer.done / (transfer.size || 1)) * 100}%"
              ></span>
            </div>
            <span class="detail">
              {state.kind === "cancelling"
                ? "Cancelling"
                : `${formatSize(transfer.done)} of ${formatSize(transfer.size)}`}
            </span>
          {/if}
        </div>
        {#if state.kind === "asking"}
          <button
            type="button"
            class="secondary sm"
            onclick={() => answer(transfer.id, true)}
          >
            Replace
          </button>
          <button
            type="button"
            class="ghost sm"
            onclick={() => answer(transfer.id, false)}
          >
            Skip
          </button>
        {:else if state.kind === "failed"}
          <button
            type="button"
            class="ghost sm"
            onclick={() => cancel(transfer.id)}
          >
            Dismiss
          </button>
        {:else if state.kind !== "cancelling"}
          <button
            type="button"
            class="ghost sm"
            onclick={() => cancel(transfer.id)}
          >
            Cancel
          </button>
        {/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .transfers {
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    list-style: none;
  }

  .transfer {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    min-height: 3rem;
    padding: var(--space-2) var(--space-4);
  }

  .transfer + .transfer {
    border-top: 1px solid var(--border);
  }

  .transfer > :global(svg) {
    color: var(--text-muted);
  }

  .what {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .name {
    overflow: hidden;
    color: var(--text-strong);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .detail {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
  }

  .detail.bad {
    color: var(--bad);
  }

  .bar {
    height: 3px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--border);
  }

  .bar span {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--accent);
    transition: width var(--dur) var(--ease);
  }
</style>
