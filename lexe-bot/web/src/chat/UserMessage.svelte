<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import { copyWithToast } from "../ui/clipboard";
import Icon from "../ui/Icon.svelte";
import Branches from "./Branches.svelte";
import Bubble from "./Bubble.svelte";
import { composerKey, MAX_MESSAGE, pastesPastCap } from "./composer";
import MessageFiles from "./MessageFiles.svelte";
import { confirmPastEffects } from "./past";

/**
 * A message of the user's and its files, with its versions, Copy, Edit (in
 * place: a new version from here, with the same files) and Rewind (back to
 * before it, its text and files in the composer). One that a routine's run
 * sent says so, and offers neither Edit nor Rewind.
 */
let {
  key,
  chat,
  content,
  running,
  effectsAfter,
}: {
  /** The block's. */
  key: string;
  chat: string;
  content: Extract<BlockContent, { kind: "user" }>;
  /** A turn runs, during which this offers neither Edit nor Rewind. */
  running: boolean;
  /** What the agent did after this, which these can't undo. */
  effectsAfter: () => string[];
} = $props();

let editing = $state(false);
let draft = $state("");
/** A paste refused for taking the text past the cap, until the next input. */
let pasteRefused = $state(false);
/** Past the cap, which the core would refuse. */
const tooLong = $derived(draft.length > MAX_MESSAGE);
/** The edit has text or the files it keeps, and isn't too long. */
const sendable = $derived(
  (!!draft.trim() || content.attachments.length > 0) && !tooLong,
);

function edit() {
  draft = content.text;
  pasteRefused = false;
  editing = true;
}

async function saveEdit() {
  if (!sendable || running) return;
  const text = draft.trim();
  if (!(await confirmPastEffects("Edit", effectsAfter()))) return;
  editing = false;
  if (text !== content.text) {
    dispatch({ kind: "edit", chat, node: content.node, text });
  }
}

async function rewind() {
  if (!(await confirmPastEffects("Rewind", effectsAfter()))) return;
  dispatch({ kind: "rewind", chat, node: content.node });
}

function onkeydown(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    editing = false;
    return;
  }
  const touch = matchMedia("(pointer: coarse)").matches;
  if (composerKey(e, { touch }) === "send") {
    e.preventDefault();
    saveEdit();
  }
}

/** Keeps out a paste that would take the text past the cap. */
function onpaste(e: ClipboardEvent & { currentTarget: HTMLTextAreaElement }) {
  const text = e.clipboardData?.getData("text/plain");
  if (!text || !pastesPastCap(e.currentTarget, text)) return;
  e.preventDefault();
  pasteRefused = true;
}
</script>

<div class="user">
  {#if editing}
    <form
      class="edit"
      onsubmit={(e) => {
        e.preventDefault();
        saveEdit();
      }}
    >
      <textarea
        aria-label="Edit message"
        bind:value={draft}
        {onkeydown}
        {onpaste}
        oninput={() => (pasteRefused = false)}
        {@attach (element) => {
          element.focus();
          element.style.height = `${element.scrollHeight}px`;
        }}
      ></textarea>
      {#if tooLong || pasteRefused}
        <p class="error-text" role="alert">
          Too long: a message can carry {MAX_MESSAGE.toLocaleString("en")}
          characters at most.
        </p>
      {/if}
      {#if content.attachments.length}
        <MessageFiles files={content.attachments} />
      {/if}
      <div class="edit-actions">
        <button
          type="button"
          class="ghost sm"
          onclick={() => (editing = false)}
        >
          Cancel
        </button>
        <button type="submit" class="sm" disabled={!sendable || running}>
          Send
        </button>
      </div>
    </form>
  {:else}
    {#if content.routine}
      <p class="routine">
        {content.routine.name ? `Routine: ${content.routine.name}` : "Routine"}
      </p>
    {/if}
    {#if content.text}<Bubble {key} text={content.text} />{/if}
    {#if content.attachments.length}
      <MessageFiles files={content.attachments} />
    {/if}
    <div class="actions">
      {#if content.branches}<Branches {chat} branches={content.branches} />{/if}
      {#if content.text}
        <button
          type="button"
          class="ghost icon sm"
          aria-label="Copy message"
          title="Copy"
          onclick={() => copyWithToast(content.text)}
        >
          <Icon name="copy" size={15} />
        </button>
      {/if}
      {#if !content.routine}
        <button
          type="button"
          class="ghost icon sm"
          aria-label="Edit message"
          title="Edit: send a new version"
          disabled={running}
          onclick={edit}
        >
          <Icon name="pencil" size={15} />
        </button>
        <button
          type="button"
          class="ghost icon sm"
          aria-label="Rewind to before this message"
          title="Rewind: back to before this message"
          disabled={running}
          onclick={rewind}
        >
          <Icon name="rewind" size={15} />
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .user {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: var(--space-1);
  }

  .routine {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  /* On hover or focus, and always on touch or at a phone's width. */
  .actions {
    display: flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease);
  }

  .user:hover .actions,
  .actions:focus-within {
    opacity: 1;
  }

  /* With versions, they always show. */
  .actions:has(:global(.branches)) {
    opacity: 1;
  }

  .actions button {
    color: var(--text-muted);
  }

  .actions button:hover {
    color: var(--text-strong);
  }

  .edit {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: min(100%, 36rem);
    padding: var(--space-3);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  .edit textarea {
    min-height: 3rem;
    max-height: 16rem;
    padding: 0;
    border: 0;
    background: none;
    line-height: var(--lh-body);
    resize: none;
  }

  .edit textarea:focus-visible {
    outline: none;
  }

  .edit:focus-within {
    outline: 2px solid var(--focus);
    outline-offset: -1px;
  }

  .edit-actions {
    display: flex;
    gap: var(--space-2);
    justify-content: flex-end;
  }

  @media (hover: none), (pointer: coarse), (max-width: 639px) {
    .actions {
      opacity: 1;
    }
  }
</style>
