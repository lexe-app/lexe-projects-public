<script lang="ts">
import type { RoutineChatView } from "../../wasm/lexe_bot_wasm.js";

/**
 * A routine's "Posting to" choice: the same chat each time, or a new one, in
 * a segmented control. That is a radio group, as the settings' `OptionList`
 * is, whose colours it takes. Under the first, an inset has two radios, for a
 * chat that exists and one yet to be made, the chosen one's field right under
 * it. It remembers what each was left at while it shows.
 */
let {
  posts,
  chats,
  loading,
  chatDeleted,
  defaultName,
  maxName,
  onpick,
}: {
  /** What is chosen. A chat to make has its name as typed. */
  posts: RoutineChatView;
  /** The home's chats. */
  chats: { id: string; label: string }[];
  /** The routine's own choice, if `chats` lacks it as it is still loading. */
  loading: string | null;
  /** The chat to make takes the place of one that was deleted. */
  chatDeleted: boolean;
  /** The name the chat to make gets if none is typed, "" if not known yet. */
  defaultName: string;
  /** The most characters of its name. */
  maxName: number;
  onpick: (posts: RoutineChatView) => void;
} = $props();

const id = $props.id();

/** A home with no chats offers no existing one. */
const offersChats = $derived(chats.length > 0 || loading !== null);
/** The chat last chosen, and the name last typed for one to make. */
let lastChat = $state<string>();
let lastName = $state<string | null>(null);
/** What "The same chat each time" last stood for. */
let lastSame = $state<"chat" | "own">("own");
/** What "The same chat each time" stands for, or would if chosen. */
const same = $derived(
  !offersChats ? "own" : posts.kind === "fresh" ? lastSame : posts.kind,
);
/** What to know of the chat to make. */
const hint = $derived(
  chatDeleted
    ? "The routine's chat was deleted, so its next run makes a new one."
    : !offersChats
      ? "The routine's first run makes the chat."
      : null,
);

/** Chooses `next`, and remembers what it was before. */
function pick(next: RoutineChatView) {
  if (posts.kind === "chat") lastChat = posts.id;
  if (posts.kind === "own") lastName = posts.name;
  if (posts.kind !== "fresh") lastSame = posts.kind;
  onpick(next);
}

function pickExisting() {
  const last = chats.find((c) => c.id === lastChat)?.id;
  const chat = last ?? loading ?? chats[0]?.id;
  if (chat) pick({ kind: "chat", id: chat });
}

function pickOwn() {
  pick({ kind: "own", name: lastName });
}
</script>

{#snippet option(label: string, checked: boolean, choose: () => void)}
  <label class="option">
    <input type="radio" name="{id}-same" {checked} onchange={choose} />
    {label}
  </label>
{/snippet}

{#snippet chatField(chat: string)}
  <div class="field">
    <label for="{id}-chat">Chat</label>
    <select
      id="{id}-chat"
      value={chat}
      onchange={(e) => pick({ kind: "chat", id: e.currentTarget.value })}
    >
      {#each chats as option (option.id)}
        <option value={option.id}>{option.label}</option>
      {/each}
      <!-- It shows, but can't be chosen again. -->
      {#if chat === loading}
        <option value={chat} disabled>A chat still loading</option>
      {/if}
    </select>
  </div>
{/snippet}

{#snippet nameField(name: string | null)}
  <div class="field">
    <label for="{id}-chat-name">Chat name (optional)</label>
    <input
      id="{id}-chat-name"
      maxlength={maxName}
      placeholder={defaultName}
      aria-describedby={hint ? `${id}-chat-hint` : undefined}
      value={name ?? ""}
      oninput={(e) =>
        pick({ kind: "own", name: e.currentTarget.value || null })}
    />
    {#if hint}<p id="{id}-chat-hint" class="hint">{hint}</p>{/if}
  </div>
{/snippet}

{#snippet segment(label: string, checked: boolean, choose: () => void)}
  <label class="segment">
    <input type="radio" name="{id}-posting" {checked} onchange={choose} />
    <span>{label} <span class="each-time">each time</span></span>
  </label>
{/snippet}

<fieldset>
  <legend>Posting to</legend>
  <div class={["segments", posts.kind === "fresh" && "second"]}>
    {@render segment(
      "The same chat",
      posts.kind !== "fresh",
      () => (same === "chat" ? pickExisting() : pickOwn()),
    )}
    {@render segment("A new chat", posts.kind === "fresh", () =>
      pick({ kind: "fresh" }),
    )}
  </div>
  {#if posts.kind !== "fresh"}
    <div class="inset">
      {#if offersChats}
        <div class="owners" role="radiogroup" aria-label="Chat">
          {@render option(
            "Use an existing chat",
            posts.kind === "chat",
            pickExisting,
          )}
          {#if posts.kind === "chat"}{@render chatField(posts.id)}{/if}
          {@render option(
            "Create a new chat for this routine",
            posts.kind === "own",
            pickOwn,
          )}
          {#if posts.kind === "own"}{@render nameField(posts.name)}{/if}
        </div>
      {:else if posts.kind === "own"}
        {@render nameField(posts.name)}
      {/if}
    </div>
  {/if}
</fieldset>

<style>
  fieldset {
    display: flex;
    flex-direction: column;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-bottom: var(--space-1);
    padding: 0;
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  select,
  input,
  input::placeholder {
    text-overflow: ellipsis;
  }

  /* Its circle and words in line with the form's checkboxes and theirs. */
  .option {
    display: flex;
    flex: none;
    gap: var(--space-3);
    align-items: center;
    min-height: 1.75rem;
    color: var(--text);
    font-size: var(--fs-sm);
    cursor: pointer;
  }

  .option input {
    flex: none;
    width: 1.125rem;
    height: 1.125rem;
    min-height: 0;
    margin: 0;
    accent-color: var(--text-strong);
  }

  /* A track, and a thumb that slides under the words chosen. */
  .segments {
    position: relative;
    display: grid;
    grid-template-columns: 1fr 1fr;
    padding: 3px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--option-bg);
  }

  .segments::before {
    position: absolute;
    inset: 3px auto 3px 3px;
    width: calc(50% - 3px);
    border-radius: calc(var(--radius) - 4px);
    background: var(--option-bg-chosen);
    box-shadow: var(--shadow-sm);
    content: "";
    transition: transform var(--dur) var(--ease);
  }

  .segments.second::before {
    transform: translateX(100%);
  }

  .segment {
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 2rem;
    padding: var(--space-1) var(--space-4);
    border-radius: calc(var(--radius) - 4px);
    color: var(--option-text);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
    line-height: 1.3;
    text-align: center;
    cursor: pointer;
  }

  .segment:hover,
  .segment:has(input:checked) {
    color: var(--text-strong);
  }

  .segment:has(input:focus-visible) {
    outline: 2px solid var(--focus);
  }

  /* The whole segment, unseen. */
  .segment input {
    position: absolute;
    inset: 0;
    height: 100%;
    min-height: 0;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }

  /* What the same chat each time calls for, set apart as its own. */
  .inset {
    margin-top: var(--space-3);
    padding: var(--space-3) var(--space-4) var(--space-4);
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  /* A field under its radio's words. */
  .owners > .field {
    margin: var(--space-1) 0 var(--space-2) calc(1.125rem + var(--space-3));
  }

  @media (max-width: 639px) {
    /* Rows a thumb can hit. */
    .option {
      min-height: 2.5rem;
    }

    /* Both in two lines, as one is too wide for half a phone. */
    .each-time {
      display: block;
    }

    .segment {
      min-height: 2.75rem;
      padding-inline: var(--space-2);
    }
  }
</style>
