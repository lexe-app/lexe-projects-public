<script lang="ts">
import PickMenu from "./PickMenu.svelte";
import PickRow from "./PickRow.svelte";

/**
 * Picks a reasoning effort: "Default", which leaves it to the model, or one
 * of `efforts`, the levels the model takes. Absent for a model with none.
 */
let {
  efforts,
  value,
  onpick,
}: {
  efforts: string[];
  /** The picked level. Null, or one not in `efforts`, is "Default". */
  value: string | null;
  /** Called with the level, or null for "Default". */
  onpick: (effort: string | null) => void;
} = $props();

const LABEL = "Reasoning effort";

const picked = $derived(
  value !== null && efforts.includes(value) ? value : null,
);

function nameOf(effort: string | null): string {
  if (effort === null) return "Default";
  return effort.charAt(0).toUpperCase() + effort.slice(1);
}
</script>

{#if efforts.length}
  <PickMenu label={LABEL} picked={nameOf(picked)} caption={LABEL}>
    {#each [null, ...efforts] as effort (effort)}
      <PickRow
        name={nameOf(effort)}
        checked={effort === picked}
        onpick={() => onpick(effort)}
      />
    {/each}
  </PickMenu>
{/if}
