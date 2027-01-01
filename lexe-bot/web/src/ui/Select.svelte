<script lang="ts" generics="T">
import PickGroup from "./PickGroup.svelte";
import PickMenu from "./PickMenu.svelte";
import PickRow from "./PickRow.svelte";
import type { Option } from "./select";

/**
 * A choice of one among `options`, in place of a native select: a button
 * that names the one whose value is `value`, which opens the menu of them
 * all, that one checked. `onpick` gets the value picked, unless it is the
 * value already. The button shows `value` until its owner changes it.
 */
let {
  label,
  id,
  value,
  options,
  onpick,
  look = "field",
  disabled = false,
  describedBy,
  placeholder = "",
}: {
  label: string;
  /** The button's `id`, for a `<label for>`. */
  id?: string;
  value: T;
  options: Option<T>[];
  onpick: (value: T) => void;
  look?: "pill" | "field" | "button";
  disabled?: boolean;
  /** The `id` of what describes it. */
  describedBy?: string;
  /** What the button says while no option has the value. */
  placeholder?: string;
} = $props();

const picked = $derived(
  options.find((option) => option.value === value)?.name ?? placeholder,
);
/** The options in order, those side by side of one group together. */
const runs = $derived.by(() => {
  const runs: { group?: string; options: Option<T>[] }[] = [];
  for (const option of options) {
    const last = runs.at(-1);
    if (last && last.group === option.group) last.options.push(option);
    else runs.push({ group: option.group, options: [option] });
  }
  return runs;
});
</script>

{#snippet rows(options: Option<T>[])}
  {#each options as option (option.value)}
    <PickRow
      name={option.name}
      checked={option.value === value}
      disabled={option.disabled}
      onpick={() => {
        if (option.value !== value) onpick(option.value);
      }}
    />
  {/each}
{/snippet}

<PickMenu {label} {id} {picked} {look} {disabled} {describedBy}>
  {#each runs as { group, options }, i (i)}
    {#if group !== undefined}
      <PickGroup title={group}>{@render rows(options)}</PickGroup>
    {:else}
      {@render rows(options)}
    {/if}
  {/each}
</PickMenu>
