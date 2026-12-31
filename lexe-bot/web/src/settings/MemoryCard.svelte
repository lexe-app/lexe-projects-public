<script lang="ts">
import { tick, untrack } from "svelte";
import type { HomeView, MemoryEntryView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, erasesEntries } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import { DROP_EDITS, daysLine, deleteDialog } from "./memory";

/**
 * A note of `home`'s memory, in Settings: its text and its days, which the
 * user may edit in place or delete. Without a `note`, a new one, in editing
 * from the first. `onclose` is told once the new one is kept or cancelled.
 */
let {
  home,
  note = null,
  canEdit = true,
  onclose,
}: {
  home: HomeView;
  note?: MemoryEntryView | null;
  /** Whether this home currently accepts edits to its memory. */
  canEdit?: boolean;
  onclose?: () => void;
} = $props();

const id = $props.id();
/** The user's text, while in editing. */
let draft = $state<string | null>(untrack(() => (note ? null : "")));
/** The note's text when the user began to edit. */
let base = $state("");
/** The text last saved, until the memory shows it or the user types on. */
let sent = $state<string | null>(null);
/** The notes there were when a new one was saved. */
let before = new Set<string>();
const days = $derived(note && daysLine(note));
/** Whether the note's text changed since the user began to edit. */
const changedUnder = $derived(
  draft !== null && !!note && note.text !== base && note.text !== sent,
);
let card = $state<HTMLElement>();
let editButton = $state<HTMLButtonElement>();

// Editing ends once the memory shows what was saved, so that a refused save
// keeps the user's text.
$effect(() => {
  if (!canEdit) {
    draft = sent = null;
    return;
  }
  if (sent === null) return;
  const kept = note
    ? note.text === sent
    : home.memory.entries.some((e) => e.text === sent && !before.has(e.id));
  if (kept) close();
});

function edit() {
  base = note?.text ?? "";
  draft = base;
}

function type(text: string) {
  draft = text;
  sent = null;
}

function save() {
  const text = draft?.trim();
  if (!text) return;
  if (text === note?.text) {
    close();
    return;
  }
  sent = text;
  if (note) {
    dispatch({ kind: "change_memory_entry", home: home.id, id: note.id, text });
  } else {
    before = new Set(home.memory.entries.map((e) => e.id));
    dispatch({ kind: "add_memory_entry", home: home.id, text });
  }
}

/** Ends the editing. Focus goes to Edit, unless it is elsewhere by now. */
async function close() {
  if (!note) {
    onclose?.();
    return;
  }
  const focused = document.activeElement;
  const held = focused === document.body || card?.contains(focused);
  draft = null;
  sent = null;
  await tick();
  if (held) editButton?.focus();
}

async function remove() {
  if (!note) return;
  if (!(await confirmDialog(deleteDialog(home, erasesEntries())))) return;
  if (home.memory.can_edit) {
    dispatch({ kind: "remove_memory_entry", home: home.id, id: note.id });
  }
}

async function showKept() {
  if (await confirmDialog(DROP_EDITS)) close();
}

/**
 * Focuses the field, its caret at the end. A note's stands where its text
 * did, so the page doesn't scroll to it.
 */
function focusEnd(field: HTMLTextAreaElement) {
  field.focus({ preventScroll: untrack(() => note !== null) });
  field.setSelectionRange(field.value.length, field.value.length);
}
</script>

<li class={[draft !== null && "editing"]} bind:this={card}>
  {#if draft === null || !canEdit}
    <p class="text" id="{id}-text">{note?.text}</p>
  {:else}
    <!-- The text lies hidden under the field, to size it: a line's end after
         it gives an empty last line its height. -->
    <div class="field">
      <div class="text" aria-hidden="true">{`${draft}\n`}</div>
      <textarea
        class="text"
        rows="1"
        aria-label={note ? "Memory" : "New memory"}
        value={draft}
        oninput={(e) => type(e.currentTarget.value)}
        {@attach focusEnd}
      ></textarea>
    </div>
  {/if}
  {#if changedUnder}
    <div class="callout warn" role="status">
      <Icon name="alert" size={16} />
      <div class="under">
        <p>This memory changed while you were editing.</p>
        <button type="button" class="ghost sm" onclick={showKept}>
          Show the new text
        </button>
      </div>
    </div>
  {/if}
  <div class="foot">
    {#if days}<p class="hint">{days}</p>{/if}
    {#if canEdit}
      <div class="actions">
        {#if draft === null}
          <button
            type="button"
            class="ghost sm edit"
            aria-describedby="{id}-text"
            bind:this={editButton}
            onclick={edit}
          >
            Edit
          </button>
          <button
            type="button"
            class="ghost sm delete"
            aria-describedby="{id}-text"
            onclick={remove}
          >
            Delete
          </button>
        {:else}
          <button
            type="button"
            class="sm"
            disabled={!draft.trim()}
            onclick={save}
          >
            Save
          </button>
          <button type="button" class="ghost sm" onclick={close}>
            Cancel
          </button>
        {/if}
      </div>
    {/if}
  </div>
</li>

<style>
  li {
    display: flex;
    flex-direction: column;
    padding: var(--space-3) var(--space-4) var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  /* The card is the field's box, so that the text stays in its place. */
  .editing {
    border-color: var(--border-strong);
  }

  .editing:has(textarea:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: -1px;
  }

  .text {
    color: var(--text-strong);
    font-size: var(--fs-sm);
    line-height: var(--lh-body);
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .field {
    display: grid;
  }

  .field > * {
    grid-area: 1 / 1;
  }

  .field > div {
    visibility: hidden;
  }

  textarea {
    min-height: 0;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: 0;
    background: none;
    resize: none;
  }

  textarea:focus-visible {
    outline: none;
  }

  /* Apart from the text over it, and as far from the buttons under it. */
  .callout {
    margin-block: var(--space-2) var(--space-1);
  }

  .under {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    align-items: flex-start;
  }

  /* The note's days, then its buttons at the right: beside the last line of
     the days where they fit there, else under it. A line is as tall as a
     button and the room over it, which keeps the buttons apart from the text,
     and from the days that they stand under. */
  .foot {
    display: flow-root;
    font-size: var(--fs-xs);
    line-height: calc(1.5rem + var(--space-1));
  }

  /* On the centre line of the buttons beside them. */
  .foot .hint {
    display: inline;
    position: relative;
    top: calc(var(--space-1) / 2);
  }

  /* At a line's bottom. As wide with either pair of buttons, so that both
     wrap alike. The last one's padding reaches into the card's, as far as
     leaves its focus ring clear of the border. */
  .actions {
    display: flex;
    float: right;
    gap: var(--space-3);
    justify-content: flex-end;
    min-width: 8.5rem;
    margin-top: var(--space-1);
    margin-right: calc(-1 * var(--space-2));
    margin-left: var(--space-3);
  }

  /* Lower than the page's small buttons, so that a short note's card is low. */
  .actions button {
    height: 1.5rem;
  }

  /* Edit and Delete have no fill to stand apart: their padding does, and
     keeps the focus ring of each clear of the other's word. */
  .edit {
    margin-right: calc(-1 * var(--space-3));
  }

  .delete {
    color: var(--bad);
  }
</style>
