<script lang="ts">
import type { SearchHit } from "../../wasm/lexe_bot_wasm.js";
import { chatPath, followLink } from "../lib/router.svelte";
import { dispatch, views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";

/**
 * The search of the chats, which the core runs on this device: the box, and
 * while it has words, the chats found in the list's place, each where its
 * text matched, which opens the chat at that message. Escape clears it. The
 * arrow keys move from the box through the chats found and back; Enter opens
 * the one with focus, or from the box the first.
 */
let {
  current,
  onnavigate,
}: {
  /** The open chat, while its page shows. */
  current: string | null;
  /** Called once a chat found is opened, to close the drawer. */
  onnavigate: () => void;
} = $props();

/**
 * The most characters of a query the core searches (`SearchView`'s
 * `MAX_QUERY_CHARS`). The box's `maxlength` counts UTF-16 code units, never
 * more than characters, so all the box shows is searched.
 */
const MAX_QUERY = 256;

// As the core has it, so that the drawer, opened again, shows the search.
let query = $state(views.search.kind === "off" ? "" : views.search.query);
let box: HTMLInputElement;
let list = $state<HTMLElement>();

/** The chats found's links, in order. */
const links = () => [...(list?.querySelectorAll<HTMLElement>("a") ?? [])];

/** Searches for `text`, as the box now has it. */
function search(text: string) {
  query = text;
  dispatch({ kind: "search", query });
}

function clear() {
  search("");
  box.focus();
}

function follow(e: MouseEvent, hit: SearchHit) {
  if (followLink(e, chatPath(hit.chat, hit.message))) onnavigate();
}

function onBoxKey(e: KeyboardEvent) {
  if (e.isComposing) return;
  if (e.key === "Escape" && query) {
    // Only the search, and not the drawer, closes.
    e.preventDefault();
    e.stopPropagation();
    clear();
  } else if (e.key === "ArrowDown" && links().length) {
    e.preventDefault();
    links()[0].focus();
  } else if (e.key === "Enter") {
    links()[0]?.click();
  }
}

function onListKey(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    e.stopPropagation();
    clear();
  } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    const all = links();
    const at = all.indexOf(document.activeElement as HTMLElement);
    const next = at + (e.key === "ArrowDown" ? 1 : -1);
    // Up from the first goes back to the box.
    (next < 0 ? box : (all[next] ?? all[at])).focus();
  }
}
</script>

<div class="box">
  <Icon name="search" size={16} />
  <input
    bind:this={box}
    value={query}
    type="search"
    maxlength={MAX_QUERY}
    placeholder="Search chats"
    aria-label="Search chats"
    autocomplete="off"
    spellcheck="false"
    oninput={(e) => search(e.currentTarget.value)}
    onkeydown={onBoxKey}
  />
</div>
{#if views.search.kind !== "off"}
  {@const found = views.search}
  {#if found.hits.length}
    <ul class="hits" aria-label="Chats found" bind:this={list}>
      {#each found.hits as hit (hit.chat)}
        {@const open = hit.chat === current}
        <li class={["hit", open && "current"]}>
          <a
            href={chatPath(hit.chat, hit.message)}
            aria-current={open ? "page" : undefined}
            onclick={(e) => follow(e, hit)}
            onkeydown={onListKey}
          >
            <span class="title">{hit.title}</span>
            {#if hit.excerpt}
              <!-- Plain text, as the core cut it: never markdown. -->
              <span class="excerpt">
                {#each hit.excerpt as span}
                  {#if span.mark}<mark>{span.text}</mark>{:else}{span.text}{/if}
                {/each}
              </span>
            {/if}
          </a>
        </li>
      {/each}
    </ul>
    {#if found.kind === "hits" && found.more}
      <p class="none">
        More chats match than are shown, so add a word to narrow the search.
      </p>
    {/if}
  {:else if found.kind === "hits"}
    <p class="none">No chats match.</p>
  {/if}
{/if}

<style>
  .box {
    position: relative;
    margin-bottom: var(--space-1);
  }

  .box :global(svg) {
    position: absolute;
    top: 50%;
    left: var(--space-3);
    color: var(--text-muted);
    pointer-events: none;
    transform: translateY(-50%);
  }

  input {
    min-height: 2.25rem;
    padding: var(--space-1) var(--space-3) var(--space-1)
      calc(var(--space-3) + 16px + var(--space-2));
    font-size: var(--fs-sm);
  }

  .hits {
    flex: 1 1 auto;
    min-height: 6rem;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  .hit {
    border-radius: var(--radius);
  }

  .hit:hover {
    background: var(--surface-2);
  }

  .hit.current {
    background: var(--surface-3);
  }

  .hit a {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-2);
    border-radius: inherit;
    color: var(--text);
    font-size: var(--fs-sm);
    text-decoration: none;
  }

  .hit a:focus-visible {
    outline-offset: -2px;
  }

  .hit.current a {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Two lines at most. */
  .excerpt {
    display: -webkit-box;
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: 400;
    line-height: 1.4;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  mark {
    border-radius: 2px;
    background: var(--accent-soft);
    color: var(--text-strong);
  }

  .none {
    padding: var(--space-1) var(--space-2);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
</style>
