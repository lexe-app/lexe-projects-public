<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { device } from "../lib/device.svelte";
import { dispatch } from "../lib/views.svelte";
import { copyWithToast } from "../ui/clipboard";
import Icon from "../ui/Icon.svelte";
import Menu from "../ui/Menu.svelte";
import { byKind } from "./attached";
import Branches from "./Branches.svelte";
import Bubble from "./Bubble.svelte";
import {
  composerKey,
  MAX_MESSAGE,
  pastesPastCap,
  TOO_LONG,
} from "./composer";
import MessageFiles from "./MessageFiles.svelte";
import MessagePictures from "./MessagePictures.svelte";
import { confirmPastEffects } from "./past";
import { tapsActions } from "./reveal";
import SnapshotAction from "./SnapshotAction.svelte";

/**
 * A message of the user's and its files, with its versions, Copy, and while
 * a message may be sent, Edit (in place: a new version from here, with the
 * same files) and a menu of Rewind (back to before it, its text and files in
 * the composer), which show on hover, focus or a tap, while the menu is
 * open, and always with versions. One that a routine's run sent says so. In
 * an incognito chat the one action is Copy.
 */
let {
  key,
  chat,
  content,
  effectsAfter,
  sends = true,
  sharesSnapshots = false,
  incognito = false,
}: {
  /** The block's. */
  key: string;
  chat: string;
  content: Extract<BlockContent, { kind: "user" }>;
  /** What the agent did after this, which these can't undo. */
  effectsAfter: () => string[];
  /** A message may be sent, which an edit does, and the composer shows. */
  sends?: boolean;
  sharesSnapshots?: boolean;
  incognito?: boolean;
} = $props();

/** Its pictures show above its text, and its other files below. */
const files = $derived(byKind(content.attachments));
const editable = $derived(sends && !incognito);
const shareable = $derived(sharesSnapshots && !!content.text.trim());
let editing = $state(false);
/** A tap showed the actions. */
let tapped = $state(false);
let draft = $state("");
/** A paste refused for taking the text past the cap, until the next input. */
let pasteRefused = $state(false);
/** The edit's form and its box, while editing. */
let form = $state<HTMLFormElement>();
let field = $state<HTMLTextAreaElement>();
/** Past the cap, which the core would refuse. */
const tooLong = $derived(draft.length > MAX_MESSAGE);
/** The edit has text or the files it keeps, and isn't too long. */
const sendable = $derived(
  (!!draft.trim() || content.attachments.length > 0) && !tooLong,
);

// Grow with the text, up to the CSS max-height, its buttons still in view.
$effect(() => {
  if (!field) return;
  void draft;
  field.style.height = "auto";
  field.style.height = `${field.scrollHeight}px`;
  showForm();
});

// As a phone's keyboard opens under the edit.
$effect(() => {
  if (!editing) return;
  addEventListener("resize", showForm);
  return () => removeEventListener("resize", showForm);
});

/** Brings the whole edit into view, where the browser may show its box alone. */
function showForm() {
  form?.scrollIntoView({ block: "nearest" });
}

function edit() {
  draft = content.text;
  pasteRefused = false;
  editing = true;
}

async function saveEdit() {
  if (!sendable || !sends) return;
  const text = draft.trim();
  if (!(await confirmPastEffects("Edit", effectsAfter()))) return;
  // The limit may have come while the user confirmed.
  if (!sends) return;
  editing = false;
  if (text !== content.text) {
    dispatch({ kind: "edit", chat, node: content.node, text });
  }
}

function tap(e: MouseEvent) {
  if (tapsActions(e)) tapped = !tapped;
}

async function rewind() {
  if (!(await confirmPastEffects("Go back", effectsAfter()))) return;
  if (!sends) return;
  dispatch({ kind: "rewind", chat, node: content.node });
}

function onkeydown(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    editing = false;
    return;
  }
  const touch = matchMedia("(pointer: coarse)").matches;
  if (composerKey(e, { sendWith: device.sendWith, touch }) === "send") {
    e.preventDefault();
    saveEdit();
  }
}

/** Keeps out a paste that would take the text past the cap. */
function onpaste(e: ClipboardEvent & { currentTarget: HTMLTextAreaElement }) {
  const text = e.clipboardData?.getData("text/plain");
  const { value, selectionStart, selectionEnd } = e.currentTarget;
  const replaced = selectionEnd - selectionStart;
  if (!text || !pastesPastCap(value.length, replaced, text)) return;
  e.preventDefault();
  pasteRefused = true;
}
</script>

<!-- A tap is a touch screen's hover; a key reaches each action itself. -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<!-- biome-ignore lint/a11y/noStaticElementInteractions: as above. -->
<div class="user" onclick={tap}>
  {#if editing}
    <form
      class="edit"
      bind:this={form}
      onsubmit={(e) => {
        e.preventDefault();
        saveEdit();
      }}
    >
      <textarea
        bind:this={field}
        aria-label="Edit message"
        bind:value={draft}
        {onkeydown}
        {onpaste}
        oninput={() => (pasteRefused = false)}
        {@attach (element) => element.focus()}
      ></textarea>
      {#if tooLong || pasteRefused}
        <p class="error-text" role="alert">{TOO_LONG}</p>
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
        <button type="submit" class="sm" disabled={!sendable || !sends}>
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
    {#if files.pictures.length}<MessagePictures {key} files={files.pictures} />{/if}
    {#if content.text}
      <Bubble {key} text={content.text} blocks={content.shown} />
    {/if}
    {#if files.others.length}<MessageFiles files={files.others} />{/if}
    <div class={["actions", (tapped || content.branches) && "shown"]}>
      {#if content.branches}<Branches {chat} branches={content.branches} />{/if}
      {#if content.text}
        <button
          type="button"
          class="ghost icon sm"
          aria-label="Copy message"
          title="Copy"
          onclick={() => copyWithToast(content.text, "Message copied")}
        >
          <Icon name="copy" size={15} />
        </button>
      {/if}
      {#if editable}
        <button
          type="button"
          class="ghost icon sm"
          aria-label="Edit message"
          title="Edit message"
          onclick={edit}
        >
          <Icon name="pencil" size={15} />
        </button>
      {/if}
      {#if editable || shareable}
        <Menu label="More for this message" triggerClass="ghost icon sm">
          {#snippet trigger()}<Icon name="more" size={15} />{/snippet}
          {#if editable}
            <button type="button" role="menuitem" onclick={rewind}>
              <Icon name="rewind" size={16} />
              Go back to before this message
            </button>
          {/if}
          {#if shareable}
            <SnapshotAction {chat} node={content.node} />
          {/if}
        </Menu>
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

  .actions {
    display: flex;
    align-items: center;
    gap: 2px;
    transition: opacity var(--dur-fast) var(--ease);
  }

  /* Hidden, they still take the keys and a screen reader, but no taps. */
  .actions:not(.shown, :focus-within, :has(:global([aria-expanded="true"]))) {
    opacity: 0;
    pointer-events: none;
  }

  @media (hover: hover) {
    .user:hover .actions {
      opacity: 1;
      pointer-events: auto;
    }
  }

  .actions > button,
  .actions :global(.menu-root > button) {
    color: var(--text-muted);
  }

  .actions > button:hover,
  .actions :global(.menu-root > button:is(:hover, [aria-expanded="true"])) {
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
    /* In a short window, as over a phone's keyboard, its buttons fit too. */
    max-height: min(16rem, 100dvh - 9rem);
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
</style>
