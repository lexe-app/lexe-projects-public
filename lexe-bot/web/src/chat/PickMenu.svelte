<script lang="ts">
import type { Snippet } from "svelte";
import Icon from "../ui/Icon.svelte";
import Menu from "../ui/Menu.svelte";

/**
 * A button naming what is picked, which opens the menu of its choices, each
 * a `PickRow`, under `caption`, if any.
 */
let {
  label,
  picked,
  caption = null,
  field = false,
  disabled = false,
  children,
}: {
  label: string;
  /** The picked choice's name. */
  picked: string;
  caption?: string | null;
  /** Drawn as a form's field, in place of the composer's quiet pill. */
  field?: boolean;
  disabled?: boolean;
  children: Snippet;
} = $props();
</script>

<div class={["picker", field && "boxed"]}>
  <Menu
    {label}
    triggerLabel="{label}: {picked}"
    triggerClass="ghost pick"
    align="start"
    {disabled}
  >
    {#snippet trigger()}
      <span class="picked">{picked}</span>
      <Icon name="chevron-down" size={14} />
    {/snippet}
    {#if caption}
      <p class="caption">{caption}</p>
      <hr />
    {/if}
    {@render children()}
  </Menu>
</div>

<style>
  /* Narrows to the room it has, where a long name is cut short. */
  .picker,
  .picker > :global(.menu-root) {
    min-width: 0;
  }

  .picker :global(.pick) {
    gap: var(--space-1);
    max-width: 100%;
    height: 2rem;
    padding: 0 var(--space-2);
    border-radius: var(--radius);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
  }

  /* A form's field, drawn as its selects are. */
  .boxed :global(.pick) {
    justify-content: space-between;
    width: 100%;
    height: auto;
    min-height: 2.75rem;
    padding: var(--space-2) var(--space-3);
    border-color: var(--border-strong);
    background: var(--surface);
    color: var(--text-strong);
    font-size: inherit;
    font-weight: inherit;
  }

  .picked {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .picker :global(.pick > svg) {
    flex: none;
    color: var(--text-muted);
  }

  /* As wide as its longest row, within the screen, where a long name wraps. */
  .picker :global(.items) {
    width: max-content;
    max-width: min(22rem, calc(100vw - 2rem));
  }

  /* Grows for a name on two lines. */
  .picker :global(.items [role="menuitemradio"]) {
    height: auto;
    min-height: 2.25rem;
    padding-block: var(--space-1);
  }

  .picker :global([role^="menuitem"] > svg) {
    flex: none;
  }

  /* Wraps within the rows' width, so the menu is no wider for it. */
  .picker :global(.caption) {
    width: 0;
    min-width: 100%;
    padding: var(--space-2) var(--space-3);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-wrap: pretty;
  }

  @media (max-width: 639px) {
    .picker :global(.items [role="menuitemradio"]) {
      min-height: 2.75rem;
    }
  }
</style>
