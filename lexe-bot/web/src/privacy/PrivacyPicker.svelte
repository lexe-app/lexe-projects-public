<script lang="ts">
import type { ModelView } from "../../wasm/lexe_bot_wasm.js";
import PickMenu from "../chat/PickMenu.svelte";
import PickRow from "../chat/PickRow.svelte";
import { relativePrice } from "../lib/format";
import { type Controls, type Mode, options } from "./controls";

let {
  view,
  mode,
  label,
  onpick,
  onlast,
}: {
  view: Controls;
  mode: Mode;
  label: string;
  onpick: (snapshot: Controls, model: ModelView) => void;
  onlast?: (snapshot: Controls) => void;
} = $props();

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
  <PickMenu {label} {picked} field disabled={rows.defaultsDisabled}>
    {#if onlast}
      <PickRow
        name="Last used"
        checked={last}
        onpick={() => onlast?.(snapshot)}
      />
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
  </PickMenu>
{/key}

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
