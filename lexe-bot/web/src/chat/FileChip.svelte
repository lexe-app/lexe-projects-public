<script lang="ts">
import { formatSize } from "../files/files";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import { shortName } from "./fileName";

/**
 * A file as a chip: its name and size, a spinner while it uploads or
 * downloads, or why it failed in place of its size. It downloads on a click
 * (`onopen`), or has buttons that try it again and remove it.
 */
let {
  name,
  size,
  busy = null,
  why = null,
  onopen,
  onretry,
  onremove,
}: {
  name: string;
  /** In bytes. */
  size: number;
  /** `Uploading` or `Downloading` while it does, for screen readers. */
  busy?: string | null;
  why?: string | null;
  onopen?: () => void;
  onretry?: () => void;
  onremove?: () => void;
} = $props();
</script>

{#snippet content()}
  {#if busy}
    <Spinner size={14} />
    <span class="sr-only">{busy}</span>
  {:else}
    <Icon name={why ? "alert" : "file"} size={16} />
  {/if}
  <span class="text">
    <span class="name">{shortName(name)}</span>
    <span class="detail">{why ?? formatSize(size)}</span>
  </span>
{/snippet}

<div class={["chip", why && "failed"]} title={name}>
  {#if onopen}
    <button
      type="button"
      class="body"
      title="Download {name}"
      onclick={onopen}
    >
      {@render content()}
    </button>
  {:else}
    <span class="body">{@render content()}</span>
  {/if}
  {#if onretry}
    <button
      type="button"
      class="ghost icon sm"
      aria-label="Try {name} again"
      title="Try again"
      onclick={onretry}
    >
      <Icon name="refresh" size={14} />
    </button>
  {/if}
  {#if onremove}
    <button
      type="button"
      class="ghost icon sm"
      aria-label="Remove {name}"
      title="Remove"
      onclick={onremove}
    >
      <Icon name="x" size={14} />
    </button>
  {/if}
</div>

<style>
  .chip {
    display: inline-flex;
    align-items: center;
    max-width: 20rem;
    border-radius: var(--radius);
    background: var(--chat-fill);
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .chip:has(.icon) {
    padding-right: var(--space-1);
  }

  .body {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    min-width: 0;
    height: auto;
    padding: var(--space-2) var(--space-3);
    border: 0;
    border-radius: inherit;
    background: none;
    color: inherit;
    font-size: inherit;
    font-weight: normal;
    line-height: 1.3;
    text-align: left;
    white-space: normal;
  }

  button.body:hover {
    background: var(--surface-3);
  }

  .text {
    display: flex;
    flex-direction: column;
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
    font-size: var(--fs-xs);
  }

  .failed .body > :global(svg),
  .failed .detail {
    color: var(--bad);
  }

  .icon {
    flex: none;
    color: var(--text-muted);
  }
</style>
