<script lang="ts">
import type { Snippet } from "svelte";
import Icon from "./Icon.svelte";
import Menu from "./Menu.svelte";
import Spinner from "./Spinner.svelte";

/**
 * A button naming what is picked, which opens the menu of its choices, each
 * a `PickRow`, maybe in a `PickGroup`, under `caption`, if any. A long list
 * scrolls. While it `waits` the menu can't be opened, and a loading circle
 * takes the chevron's place.
 */
let {
  label,
  id,
  describedBy,
  picked,
  look = "pill",
  caption = null,
  disabled = false,
  waits = null,
  touchTarget = false,
  below = false,
  button = $bindable(),
  children,
}: {
  label: string;
  /** The button's `id`, for a `<label for>`. */
  id?: string;
  /** The `id` of what describes it. */
  describedBy?: string;
  /** The picked choice's name. */
  picked: string;
  /**
   * How the button is drawn: the composer's quiet pill, a form's field, or a
   * small standard button.
   */
  look?: "pill" | "field" | "button";
  caption?: string | null;
  disabled?: boolean;
  /**
   * What the pick waits on, if anything: "named" while it is on its way,
   * and "unnamed" while it isn't known yet, when `picked` keeps its room
   * unseen and unsaid, so that the button is as wide as it is likely to be.
   */
  waits?: "named" | "unnamed" | null;
  /** On a phone, the button is tall enough to tap with ease. */
  touchTarget?: boolean;
  /** Keep the choices below the trigger to leave the picker captions visible. */
  below?: boolean;
  button?: HTMLButtonElement;
  children: Snippet;
} = $props();

const unnamed = $derived(waits === "unnamed");
</script>

<div
  class={[
    "picker",
    look === "pill" && "quiet",
    look === "field" && "boxed",
    touchTarget && "touch-target",
  ]}
>
  <Menu
    {label}
    triggerLabel={unnamed ? label : `${label}: ${picked}`}
    triggerId={id}
    triggerDescriptionId={describedBy}
    triggerClass="pick {look === "button" ? "secondary sm" : "ghost"}"
    align="start"
    {disabled}
    {below}
    busy={waits !== null}
    bind:button
  >
    {#snippet trigger()}
      <span
        class={["picked", unnamed && "unseen"]}
        aria-hidden={unnamed || undefined}
      >
        {picked}
      </span>
      {#if waits}
        <span class="circle"><Spinner size={12} /></span>
      {:else}
        <Icon name="chevron-down" size={14} />
      {/if}
    {/snippet}
    {#if caption}
      <p class="caption">{caption}</p>
      <hr>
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
  }

  /* Filled while open, as a ghost button is. */
  .picker :global(.pick.secondary[aria-expanded="true"]) {
    background: var(--surface-2);
  }

  .quiet :global(.pick) {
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
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--text-strong);
    font-size: inherit;
    font-weight: inherit;
  }

  /* The padding keeps a "g" whole under the cut, and the margin its place. */
  .picked {
    min-width: 0;
    margin-block: -0.2em;
    padding-block: 0.2em;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .unseen {
    visibility: hidden;
  }

  /* The loading circle, in a box of the chevron's size. */
  .circle {
    display: grid;
    flex: none;
    place-items: center;
    width: 14px;
    height: 14px;
  }

  /* It keeps the focus while it waits, and looks as it does at rest. */
  .picker :global(.pick[aria-busy="true"]) {
    cursor: default;
  }

  .picker:not(.boxed) :global(.pick[aria-busy="true"]:hover) {
    background: transparent;
  }

  .picker :global(.pick > svg) {
    flex: none;
    color: var(--text-muted);
  }

  /* As wide as its longest row, within the screen, where a long name wraps. */
  .picker :global(.items) {
    width: max-content;
    max-width: min(22rem, calc(100vw - 2rem));
    max-height: min(50dvh, 24rem);
    overflow-y: auto;
    /* Past either end of it, the page behind stays still. */
    overscroll-behavior: contain;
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
    .touch-target :global(.pick) {
      min-height: 2.75rem;
    }

    .picker :global(.items [role="menuitemradio"]) {
      min-height: 2.75rem;
    }
  }
</style>
