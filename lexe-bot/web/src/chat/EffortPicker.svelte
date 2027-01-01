<script lang="ts">
import PickMenu from "../ui/PickMenu.svelte";
import PickRow from "../ui/PickRow.svelte";

const CAPTION = "Reasoning effort";

/**
 * Picks a reasoning effort: "Default", which leaves it to the model, or one
 * of `efforts`, the levels the model takes. Absent for a model with none.
 * With `lastUsed`, "Last used" is a choice too, above them. While it `waits`
 * it can't be opened, and shows a loading circle.
 */
let {
  efforts,
  value,
  label = CAPTION,
  field = false,
  waits = null,
  lastUsed,
  onpick,
}: {
  efforts: string[];
  /** The picked level. Null, or one not in `efforts`, is "Default". */
  value: string | null;
  label?: string;
  /** Drawn as a form's field, in place of the composer's quiet pill. */
  field?: boolean;
  /**
   * What the pick waits on, if anything: "named" while it is on its way,
   * and "unnamed" until the effort is known, when the picker names none
   * and only keeps the room of `value`.
   */
  waits?: "named" | "unnamed" | null;
  /** "Last used", offered: whether it is the choice, and its pick. */
  lastUsed?: { chosen: boolean; onpick: () => void };
  /** Called with the level, or null for "Default". */
  onpick: (effort: string | null) => void;
} = $props();

const level = $derived(
  value !== null && efforts.includes(value) ? value : null,
);
const picked = $derived(lastUsed?.chosen ? "Last used" : nameOf(level));

function nameOf(effort: string | null): string {
  if (effort === null) return "Default";
  return effort.charAt(0).toUpperCase() + effort.slice(1);
}
</script>

{#if efforts.length}
  <PickMenu
    {label}
    {picked}
    look={field ? "field" : "pill"}
    {waits}
    caption={CAPTION}
  >
    {#if lastUsed}
      <PickRow
        name="Last used"
        checked={lastUsed.chosen}
        onpick={lastUsed.onpick}
      />
    {/if}
    {#each [null, ...efforts] as effort (effort)}
      <PickRow
        name={nameOf(effort)}
        checked={!lastUsed?.chosen && effort === level}
        onpick={() => onpick(effort)}
      />
    {/each}
  </PickMenu>
{/if}
