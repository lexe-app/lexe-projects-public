<script lang="ts">
import { onMount } from "svelte";
import type { SnapshotReviewView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, views } from "../lib/views.svelte";
import CopyLink from "../ui/CopyLink.svelte";
import Spinner from "../ui/Spinner.svelte";

let {
  review,
  fallback,
}: {
  review: SnapshotReviewView;
  fallback?: HTMLButtonElement;
} = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
let cancel = $state<HTMLButtonElement>();
let opener: HTMLElement | null = null;
const selected = $derived(review.messages.filter((row) => row.included).length);
const sharing = $derived(review.status.kind === "sharing");
const shared = $derived.by(() => {
  if (review.status.kind !== "shared" || views.session?.kind !== "ready") {
    return undefined;
  }
  const { id } = review.status;
  return views.session.account.shares?.find((copy) => copy.id === id);
});

onMount(() => {
  opener = document.activeElement as HTMLElement | null;
  dialog.showModal();
  cancel?.focus();
});

function close() {
  dispatch({ kind: "close_snapshot", review: review.id });
  if (opener?.isConnected && opener !== document.body) {
    opener.focus({ preventScroll: true });
  } else {
    fallback?.focus({ preventScroll: true });
  }
}

function pressShare() {
  if (!sharing) dispatch({ kind: "share_snapshot", review: review.id });
}
</script>

<svelte:window onpopstate={() => dialog.close()} />

<!-- The click targets the backdrop. Escape takes the dialog's cancel event. -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<dialog
  bind:this={dialog}
  class:snapshot-review={review.status.kind !== "shared"}
  aria-labelledby="{id}-title"
  aria-describedby={review.status.kind === "shared" ? undefined : `${id}-holds`}
  onclick={(e) => {
    if (e.target === dialog && !sharing) dialog.close();
  }}
  oncancel={(e) => {
    if (sharing) e.preventDefault();
  }}
  onclose={close}
>
  {#if review.status.kind === "shared"}
    <div class="success">
      <h2 id="{id}-title">Snapshot shared</h2>
      <div class="buttons">
        <button
          type="button"
          class="ghost"
          onclick={() => dialog.close()}
          {@attach (element) => {
            if (!shared || shared.stopping) element.focus();
          }}
        >
          Done
        </button>
        {#if shared}
          <CopyLink share={shared} focus />
        {/if}
      </div>
    </div>
  {:else}
    <div class="review">
      <header>
        <h2 id="{id}-title">Share snapshot</h2>
      </header>
      <div class="panes">
        <section class="selection" aria-labelledby="{id}-messages">
          <div class="selection-header">
            <h3 id="{id}-messages">Messages</h3>
            <p class="muted small" role="status" aria-atomic="true">
              {`${selected} of ${review.messages.length} messages`}
            </p>
          </div>
          <div class="rows">
            {#each review.messages as message (message.id)}
              {@const last = message.included && selected === 1}
              <label class="row">
                <input
                  type="checkbox"
                  checked={message.included}
                  disabled={sharing || last}
                  onchange={(e) =>
                    dispatch({
                      kind: "select_snapshot_message",
                      review: review.id,
                      message: message.id,
                      included: e.currentTarget.checked,
                    })}
                >
                <span class="message">
                  <span class="speaker">{message.speaker}</span>
                  <span class="excerpt">{message.excerpt}</span>
                </span>
              </label>
            {/each}
          </div>
        </section>
        <section class="document" aria-labelledby="{id}-markdown">
          <h3 id="{id}-markdown">Markdown preview</h3>
          <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard scrolling) -->
          <!-- biome-ignore lint/a11y/noNoninteractiveTabindex: keyboard scrolling. -->
          <pre tabindex="0">{review.text}</pre>
        </section>
      </div>
      <footer>
        <p id="{id}-holds">
          Anyone with the link can read this copy.
          {"Attachments, files and tool steps are left out."}
        </p>
        {#if review.status.kind === "failed"}
          <p class="error-text small" role="alert">{review.status.why}</p>
        {/if}
        <div class="buttons">
          <button
            bind:this={cancel}
            type="button"
            class="ghost"
            disabled={sharing}
            onclick={() => dialog.close()}
          >
            Cancel
          </button>
          <button type="button" aria-disabled={sharing} onclick={pressShare}>
            {#if sharing}
              <Spinner size={14} />
              Sharing…
            {:else}
              Share
            {/if}
          </button>
        </div>
      </footer>
    </div>
  {/if}
</dialog>

<style>
dialog {
  width: min(60rem, calc(100vw - 2rem));
  max-height: calc(100dvh - 2rem);
  overflow: hidden;
}

dialog:has(.success) {
  width: min(28rem, calc(100vw - 2rem));
}

.review {
  display: grid;
  grid-template: auto minmax(0, 1fr) auto / minmax(0, 1fr);
  max-height: min(44rem, calc(100dvh - 2rem - 2px));
}

header,
footer,
.success {
  padding: var(--space-4) var(--space-6);
}

h2,
h3,
p {
  margin: 0;
}

h3 {
  color: var(--text-strong);
  font-size: var(--fs-sm);
}

.panes {
  display: grid;
  grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
  min-height: 0;
  gap: var(--space-4);
  padding-inline: var(--space-6);
  padding-bottom: var(--space-4);
}

.selection,
.document {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  gap: var(--space-2);
  min-height: 0;
}

.selection-header {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: baseline;
  gap: var(--space-1) var(--space-2);
}

.rows,
pre {
  overflow: auto;
  overscroll-behavior: contain;
  border: 1px solid var(--border);
  border-radius: var(--radius);
}

.row {
  display: flex;
  gap: var(--space-3);
  align-items: flex-start;
  padding: var(--space-3);
  cursor: pointer;
}

.row:hover,
.row:focus-within {
  background: var(--surface-2);
}

.row + .row {
  border-top: 1px solid var(--border);
}

input {
  flex: none;
  margin: 0.2em 0 0;
}

.message {
  min-width: 0;
  font-size: var(--fs-sm);
  overflow-wrap: anywhere;
}

.speaker {
  display: block;
  font-weight: var(--fw-label);
  color: var(--text-strong);
}

.excerpt {
  display: -webkit-box;
  overflow: hidden;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  line-clamp: 2;
  color: var(--text-muted);
  white-space: pre-line;
}

pre {
  margin: 0;
  padding: var(--space-3);
  background: var(--surface-2);
  font-size: var(--fs-sm);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

footer {
  border-top: 1px solid var(--border);
  display: grid;
  gap: var(--space-2);
}

footer p {
  font-size: var(--fs-sm);
}

.buttons {
  display: flex;
  justify-content: flex-end;
  gap: var(--space-2);
}

.success .buttons {
  margin-top: var(--space-4);
}

@media (max-width: 639px) {
  :global(html:has(dialog.snapshot-review[open])) {
    overflow: hidden;
  }

  dialog.snapshot-review {
    width: 100dvw;
    max-width: none;
    height: 100dvh;
    max-height: none;
    margin: 0;
    border: 0;
    border-radius: 0;
  }

  .review {
    height: 100%;
    max-height: none;
  }

  header,
  footer,
  .success {
    padding-inline: var(--space-4);
  }

  footer {
    padding-bottom: max(var(--space-4), env(safe-area-inset-bottom));
  }

  .panes {
    display: block;
    overflow: auto;
    overscroll-behavior: contain;
    padding-inline: var(--space-4);
  }

  .selection,
  .document {
    display: block;
  }

  .document {
    margin-top: var(--space-4);
  }

  .rows,
  pre {
    overflow: visible;
    margin-top: var(--space-2);
  }

  .buttons :global(button) {
    flex: 1;
    min-width: 0;
    min-height: 2.75rem;
    padding-inline: var(--space-2);
  }
}
</style>
