<script lang="ts">
import type { ModelView } from "../../wasm/lexe_bot_wasm.js";
import { multiplier, spokenMultiplier } from "../lib/format";
import Icon from "../ui/Icon.svelte";
import Menu from "../ui/Menu.svelte";

/**
 * Picks a model: a button naming the picked one opens a menu of `models`,
 * each with its cost against the cheapest model's and its price, where it
 * has them.
 */
let {
  models,
  value,
  label,
  field = false,
  onpick,
}: {
  models: ModelView[];
  /** The picked model's id. */
  value: string | null;
  label: string;
  /** Drawn as a form's field, in place of the composer's quiet pill. */
  field?: boolean;
  onpick: (id: string) => void;
} = $props();

const picked = $derived(
  models.find((m) => m.id === value)?.name ?? "Default model",
);
const costed = $derived(models.some((m) => m.relative_cost !== null));
const priced = $derived(models.some((m) => m.price !== null));

/** A row as a screen reader says it, or `undefined` for its text alone. */
function spoken(model: ModelView): string | undefined {
  const { name, relative_cost: cost, price } = model;
  if (cost === null && price === null) return undefined;
  const parts = [name];
  if (cost !== null) parts.push(spokenMultiplier(cost));
  if (price !== null) parts.push(`${price}, in credits per million tokens`);
  return parts.join(", ");
}
</script>

<div class={["picker", field && "boxed"]}>
  <Menu
    {label}
    triggerLabel="{label}: {picked}"
    triggerClass="ghost pick"
    align="start"
    disabled={!models.length}
  >
    {#snippet trigger()}
      <span class="picked">{picked}</span>
      <Icon name="chevron-down" size={14} />
    {/snippet}
    <!-- Each costed or priced row says so itself, to a screen reader. -->
    {#if costed}
      <p class="caption" aria-hidden="true">Cost against the cheapest model</p>
    {/if}
    {#if priced}
      <p class="caption" aria-hidden="true">
        Prices in credits per million tokens
      </p>
    {/if}
    {#each models as model (model.id)}
      {@const cost = model.relative_cost}
      <button
        type="button"
        role="menuitemradio"
        aria-checked={model.id === value}
        aria-label={spoken(model)}
        onclick={() => onpick(model.id)}
      >
        <Icon name="check" size={16} />
        <span class="text">
          <span class="name">{model.name}</span>
          {#if model.price !== null}
            <span class="price">{model.price}</span>
          {/if}
        </span>
        {#if cost !== null}
          <span class="cost">{multiplier(cost)}</span>
        {/if}
      </button>
    {/each}
  </Menu>
</div>

<style>
  /* The composer's quiet pill, its text in line with the message's. */
  .picker {
    margin-left: calc(-1 * var(--space-2));
  }

  .picker :global(.pick) {
    gap: var(--space-1);
    height: 2rem;
    padding: 0 var(--space-2);
    border-radius: var(--radius);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
  }

  /* A form's field, drawn as its selects are. */
  .boxed {
    margin-left: 0;
  }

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

  /* As wide as its longest row, which never wraps, within the screen. */
  .picker :global(.items) {
    width: max-content;
    max-width: min(22rem, calc(100vw - 2rem));
  }

  .caption {
    padding: var(--space-1) var(--space-3);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  /* Tall enough for a price under the name. */
  .picker [role="menuitemradio"] {
    height: auto;
    min-height: 2.25rem;
    padding-block: var(--space-1);
  }

  @media (max-width: 639px) {
    .picker [role="menuitemradio"] {
      min-height: 2.75rem;
    }
  }

  [role="menuitemradio"] > :global(svg) {
    flex: none;
  }

  [role="menuitemradio"][aria-checked="false"] > :global(svg) {
    visibility: hidden;
  }

  /* The name, and its price under it. */
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .price {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }

  .cost {
    flex: none;
    margin-left: auto;
    padding-left: var(--space-4);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }
</style>
