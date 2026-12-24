<script lang="ts">
import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, erasesDeleted } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import {
  changedLine,
  clearDialog,
  DROP_EDITS,
  memoryBlock,
  memoryCount,
  memoryIntro,
} from "./memory";

/**
 * What `home`'s agent remembers, in Settings: the text, which the user may
 * edit, save or clear, and who changed it last. `on` is the account's
 * switch, off of which no new chat starts with it. `shown` is whether the page
 * shows it, or keeps it hidden.
 */
let { home, on, shown }: { home: HomeView; on: boolean; shown: boolean } =
  $props();

const id = $derived(memoryBlock(home.id));
const kept = $derived(home.memory.text);
/** The user's text, while it differs from what is kept. */
let draft = $state<string | null>(null);
/** What was kept when the user began to edit. */
let base = $state("");
const value = $derived(draft ?? kept);
/** Whether the field differs from what is kept, until a save is kept. */
const edited = $derived(draft !== null && draft !== kept);
const count = $derived(memoryCount(value, home.memory.max_len));
const changed = $derived(changedLine(home.memory.changed));
/** Who changed what is kept since the user began to edit, if anyone did. */
const changedUnder = $derived(
  edited && kept !== base ? home.memory.changed?.by : undefined,
);
let field = $state<HTMLTextAreaElement>();

// Edits that come to what is kept are no edits, as once a save is kept.
$effect(() => {
  if (draft === kept) draft = null;
});

// Grow with the text, which has a height only while it shows.
$effect(() => {
  if (!field || !shown) return;
  void value;
  field.style.height = "auto";
  const border = field.offsetHeight - field.clientHeight;
  field.style.height = `${field.scrollHeight + border}px`;
});

function edit(text: string) {
  if (draft === null) base = kept;
  draft = text;
}

function save() {
  if (!edited || draft === null || count?.over) return;
  dispatch({ kind: "set_memory", home: home.id, text: draft });
}

async function clear() {
  if (!(await confirmDialog(clearDialog(home, erasesDeleted())))) return;
  draft = null;
  dispatch({ kind: "set_memory", home: home.id, text: "" });
}

async function showKept() {
  if (await confirmDialog(DROP_EDITS)) draft = null;
}
</script>

<div class="memory" {id} tabindex="-1">
  <h4 id="{id}-title">What your agent remembers</h4>
  <p class="hint" id="{id}-intro">
    {memoryIntro(home)}
    {#if !on}<strong>Memory is off.</strong>{/if}
  </p>
  {#if changedUnder}
    <div class="callout warn" role="status">
      <Icon name="alert" size={16} />
      <div class="under">
        <p>
          {changedUnder === "agent"
            ? "Your agent changed the memory while you were editing."
            : "The memory changed on another device while you were editing."}
        </p>
        <button type="button" class="ghost sm" onclick={showKept}>
          Show the new text
        </button>
      </div>
    </div>
  {/if}
  <textarea
    bind:this={field}
    rows="4"
    aria-labelledby="{id}-title"
    aria-describedby="{id}-intro"
    placeholder="Nothing yet. Your agent adds to the memory as it learns what matters, and you can write here yourself."
    {value}
    oninput={(e) => edit(e.currentTarget.value)}
  ></textarea>
  {#if changed || count || kept}
    <div class="status">
      {#if changed}<p class="hint changed">{changed}</p>{/if}
      {#if count}
        <p class={["hint", "count", count.over && "over"]}>{count.line}</p>
      {/if}
      {#if kept}
        <button type="button" class="ghost sm end" onclick={clear}>
          Clear
        </button>
      {/if}
    </div>
  {/if}
  {#if edited}
    <div class="actions">
      <button type="button" class="sm" disabled={count?.over} onclick={save}>
        Save
      </button>
      <button type="button" class="ghost sm" onclick={() => (draft = null)}>
        Cancel
      </button>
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

  textarea {
    max-height: 32rem;
    resize: none;
    font-size: var(--fs-sm);
    line-height: var(--lh-body);
  }

  .under {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    align-items: flex-start;
  }

  /* Who changed it, then its count and Clear at the right. */
  .status {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    align-items: center;
    justify-content: flex-end;
  }

  .changed {
    margin-right: auto;
  }

  .count {
    font-variant-numeric: tabular-nums;
  }

  .count.over {
    color: var(--bad);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
