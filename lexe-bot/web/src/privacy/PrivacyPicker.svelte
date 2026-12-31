<script lang="ts">
import type { ModelView } from "../../wasm/lexe_bot_wasm.js";
import PickMenu from "../chat/PickMenu.svelte";
import PickRow from "../chat/PickRow.svelte";
import ModelPricesDialog from "../credits/ModelPricesDialog.svelte";
import { relativePrice } from "../lib/format";
import { hasPrices } from "../lib/models";
import Icon from "../ui/Icon.svelte";
import { type Controls, type Mode, options } from "./controls";

let {
  view,
  mode,
  label,
  onpick,
  onlast,
  lastModel = null,
  prices = false,
}: {
  view: Controls;
  mode: Mode;
  label: string;
  onpick: (snapshot: Controls, model: ModelView) => void;
  /** The model name to show beside Last used, when known. */
  lastModel?: string | null;
  /** Show per-token prices and a link to their explanation when available. */
  prices?: boolean;
  onlast?: (snapshot: Controls) => void;
} = $props();

let explaining = $state(false);
const rows = $derived(options(view, mode));
const last = $derived(rows.value === null);
const picked = $derived(
  last ? "Last used" : (rows.selected?.name ?? "Unavailable model"),
);
const groups = [
  { level: "tee", name: "TEE" },
  { level: "zdr", name: "Outside a TEE" },
] as const;
</script>

{#key view}
  {@const snapshot = view}
  <PickMenu {label} {picked} field below disabled={rows.defaultsDisabled && !prices}>
    {#if onlast}
      <PickRow
        name="Last used"
        disabled={rows.defaultsDisabled}
        checked={last}
        onpick={() => onlast?.(snapshot)}
      >
        {#if lastModel}<span class="cost">{lastModel}</span>{/if}
      </PickRow>
    {/if}
    {#each groups as group (group.level)}
      {@const models = rows.listed.filter((m) => m.level === group.level)}
      {#if models.length}
        <fieldset>
          <legend>{group.name}</legend>
          {#each models as model (model.id)}
            {@const disabled = !rows.available.includes(model)}
            <PickRow
              name={model.name}
              checked={!disabled && rows.value === model.id}
              {disabled}
              onpick={() => onpick(snapshot, model)}
            >
              {#if model.with_plan}
                <span class="cost">{model.with_plan}</span>
              {:else if model.relative_cost !== null}
                <span class="cost">{relativePrice(model.relative_cost)}</span>
              {/if}
            </PickRow>
          {/each}
          {#if group.level === "zdr"}
            <p class="caption">
              The model’s host can read the chat when it runs outside a TEE.
            </p>
          {/if}
        </fieldset>
      {/if}
    {/each}
    {#if !rows.available.length}
      <p class="caption">No eligible models available.</p>
    {/if}
    {#if prices && hasPrices(view.models)}
      <hr />
      <button type="button" role="menuitem" onclick={() => (explaining = true)}>
        <Icon name="coins" size={16} /> How model prices work
      </button>
    {/if}
  </PickMenu>
{/key}

{#if explaining}
  <ModelPricesDialog models={view.models} onclose={() => (explaining = false)} />
{/if}

<style>
fieldset {
  min-width: 0;
  margin: 0;
  padding: 0;
  border: 0;
}

legend {
  padding: var(--space-2) var(--space-3) var(--space-1);
  color: var(--text-muted);
  font-size: var(--fs-xs);
  font-weight: var(--fw-label);
}

.cost {
  flex: none;
  margin-left: auto;
  color: var(--text-muted);
  font-size: var(--fs-xs);
  font-variant-numeric: tabular-nums;
}
</style>
