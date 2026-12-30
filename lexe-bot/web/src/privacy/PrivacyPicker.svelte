<script lang="ts">
import type { ModelView } from "../../wasm/lexe_bot_wasm.js";
import LevelLock from "../chat/LevelLock.svelte";
import { turnLevel } from "../chat/level";
import PickMenu from "../chat/PickMenu.svelte";
import PickRow from "../chat/PickRow.svelte";
import { relativePrice } from "../lib/format";
import { type Mode, options, type PrivacyView } from "./controls";

let {
  view,
  mode,
  label,
  onpick,
  onlast,
}: {
  view: PrivacyView;
  mode: Mode | "chat";
  label: string;
  onpick: (snapshot: PrivacyView, model: ModelView) => void;
  onlast?: (snapshot: PrivacyView) => void;
} = $props();

const rows = $derived(options(view, mode));
const field = $derived(mode !== "chat");
const last = $derived(field && rows.value === null);
const picked = $derived(
  last ? "Last used" : (rows.selected?.name ?? "Unavailable model"),
);
const groups = [
  { level: "tee", name: "TEE" },
  { level: "zdr", name: "Non-TEE" },
] as const;
</script>

{#key view}
  {@const snapshot = view}
  <PickMenu
    {label}
    {picked}
    {field}
    disabled={field ? rows.defaultsDisabled : !rows.listed.length}
  >
    {#if !field && view.preferences.teeOnly && rows.selected?.level === "zdr"}
      <p class="caption">
        {rows.selected.name}
        is a non-TEE model. TEE models only is on.
      </p>
    {/if}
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
            {@const level = field
              ? null
              : turnLevel(model, view.home, view.chat?.level)}
            <PickRow
              name={model.name}
              checked={!disabled && rows.value === model.id}
              {disabled}
              onpick={() => onpick(snapshot, model)}
            >
              {#if level}
                <LevelLock {level} />
              {/if}
              {#if model.with_plan}
                <span class="cost">{model.with_plan}</span>
              {:else if model.relative_cost !== null}
                <span class="cost">{relativePrice(model.relative_cost)}</span>
              {/if}
            </PickRow>
          {/each}
          {#if group.level === "zdr"}
            <p class="caption">
              {models.map((m) => m.name).join(", ")}
              {models.length === 1 ? "uses" : "use"}
              zero data retention (ZDR). The host can read the chat. It promises
              to keep nothing, except flagged content.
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
