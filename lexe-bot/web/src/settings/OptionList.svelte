<script lang="ts" generics="T extends string">
import Icon from "../ui/Icon.svelte";

/**
 * The options of a setting of which one is chosen, as radios without their
 * circles: a box of rows, where the chosen one has a fill of its own and a
 * check, and the others recede. The `fieldset` around it names the setting
 * and holds its hints.
 */
let {
  name,
  options,
  value,
  onpick,
}: {
  /** The radios' name, the page's own. */
  name: string;
  /** Each option's value and its words. */
  options: [T, string][];
  /** The option chosen. */
  value: T;
  /**
   * Called with the option the user picks. If it returns false, the one that
   * was chosen stays so until `value` changes.
   */
  // biome-ignore lint/suspicious/noConfusingVoidType: most return nothing.
  onpick: (option: T) => void | false;
} = $props();

let list: HTMLElement;

function pick(option: T) {
  if (onpick(option) !== false) return;
  const chosen = options.findIndex(([option]) => option === value);
  list.querySelectorAll("input")[chosen].checked = true;
}
</script>

<div class="options" bind:this={list}>
  {#each options as [option, label] (option)}
    <label class="option">
      <input
        type="radio"
        {name}
        checked={option === value}
        onchange={() => pick(option)}
      />
      {label}
      <Icon name="check" />
    </label>
  {/each}
</div>

<style>
  .options {
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .option {
    --row: 40px;

    position: relative;
    display: flex;
    gap: var(--space-3);
    align-items: center;
    justify-content: space-between;
    min-height: var(--row);
    padding: var(--space-1) var(--space-4);
    background: var(--option-bg) padding-box;
    color: var(--option-text);
    font-size: var(--fs-sm);
    cursor: pointer;
  }

  /* The line between two rows, past the row's own height. */
  .option + .option {
    min-height: calc(var(--row) + 1px);
    border-top: 1px solid var(--border);
  }

  /* The box's corners, inside its outline. */
  .option:first-child {
    border-top-left-radius: calc(var(--radius) - 1px);
    border-top-right-radius: calc(var(--radius) - 1px);
  }

  .option:last-child {
    border-bottom-right-radius: calc(var(--radius) - 1px);
    border-bottom-left-radius: calc(var(--radius) - 1px);
  }

  .option:hover {
    background-color: var(--option-bg-hover);
  }

  .option:has(input:checked) {
    background-color: var(--option-bg-chosen);
    color: var(--text);
  }

  .option:not(:has(input:checked)) > :global(svg) {
    visibility: hidden;
  }

  .option:has(input:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }

  /* The whole row, unseen. */
  input {
    position: absolute;
    inset: 0;
    height: 100%;
    min-height: 0;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }

  @media (max-width: 639px) {
    .option {
      --row: 44px;
    }
  }
</style>
