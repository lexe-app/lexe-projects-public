<script lang="ts">
import { type Snippet, tick } from "svelte";
import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, erasesEntries } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import { keepFocus } from "../ui/refocus.svelte";
import MemoryCard from "./MemoryCard.svelte";
import {
  changedLine,
  clearDialog,
  count,
  memoryBlock,
  memoryIntro,
} from "./memory";

/**
 * What `home`'s agent remembers, in Settings: a card for each note, which
 * the user may edit or delete, one for a note the user adds, and who changed
 * the memory last. `on` is the account's switch, off of which no new chat
 * starts with it.
 */
let {
  home,
  on,
  homeLink,
}: {
  home: HomeView;
  on: boolean;
  /** A link from the memory back to its home or to pairing it. */
  homeLink?: Snippet;
} = $props();

const id = $derived(memoryBlock(home.id));
const canEdit = $derived(home.memory.can_edit === true);
const notes = $derived(home.memory.entries);
const taken = $derived(count(home.memory.len, home.memory.max_len));
const changed = $derived(changedLine(home.memory.changed));
/** Whether the card of a new note is open. */
let adding = $state(false);
let addButton = $state<HTMLButtonElement>();

let list = $state<HTMLElement>();
/** What had focus in the list as the notes last changed. */
let focused: HTMLElement | null = null;
// A card that moves in the list loses its focus, as a field being typed in.
keepFocus(
  (element) => {
    focused = list?.contains(element) ? (element as HTMLElement) : null;
    return focused !== null;
  },
  () => notes,
  () => focused,
);

$effect(() => {
  if (!canEdit) adding = false;
});

async function added() {
  adding = false;
  await tick();
  addButton?.focus();
}

async function clear() {
  if (!(await confirmDialog(clearDialog(home, erasesEntries())))) return;
  if (canEdit) dispatch({ kind: "clear_memory", home: home.id });
}
</script>

<div class="memory" {id} tabindex="-1">
  <h4 id="{id}-title">What your agent remembers</h4>
  <p class="hint">
    {memoryIntro(home)}
    {#if !on}<strong>Memory is off.</strong>{/if}
  </p>
  {#if canEdit}
    <button
      type="button"
      class="secondary sm add"
      disabled={adding}
      bind:this={addButton}
      onclick={() => (adding = true)}
    >
      Add a memory
    </button>
  {/if}
  {@render homeLink?.()}
  {#if (canEdit && adding) || notes.length}
    <ul aria-labelledby="{id}-title" bind:this={list}>
      {#if canEdit && adding}<MemoryCard {home} onclose={added} />{/if}
      {#each notes as note (note.id)}
        <MemoryCard {home} {note} {canEdit} />
      {/each}
    </ul>
  {:else}
    <p class="muted small none">
      Nothing yet. Your agent adds memories as it learns what matters, and
      {#if canEdit}you can add one yourself.{:else}keeps them here.{/if}
    </p>
  {/if}
  {#if changed || taken || notes.length}
    <div class="status">
      {#if changed}<p class="hint changed">{changed}</p>{/if}
      {#if taken}
        <p class={["hint", "count", taken.over && "over"]}>{taken.line}</p>
      {/if}
      {#if canEdit && notes.length}
        <button type="button" class="ghost sm end" onclick={clear}>
          Clear
        </button>
      {/if}
    </div>
  {/if}
  <p class="hint">
    A chat keeps the memory it started with, so changes show only in new
    chats.
  </p>
</div>

<style>
  .memory {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .memory:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: var(--space-1);
  }

  /* As far above its words as the other parts' titles are. */
  h4 {
    margin-bottom: var(--space-1);
  }

  strong {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .add {
    align-self: flex-start;
    margin-block: var(--space-1);
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* Apart from the hint under it. */
  .none {
    margin-bottom: var(--space-2);
  }

  /* Who changed it, then its count and Clear at the right. */
  .status {
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--space-3);
    align-items: center;
    justify-content: flex-end;
  }

  /* As tall as Clear, so that it stands as far under the list on a row of its
     own as beside Clear. */
  .changed {
    margin-right: auto;
    padding-block: calc((2rem - var(--fs-xs) * 1.5) / 2);
  }

  .count {
    font-variant-numeric: tabular-nums;
  }

  .count.over {
    color: var(--bad);
  }
</style>
