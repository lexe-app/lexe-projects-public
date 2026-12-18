<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import { copyWithToast } from "../ui/clipboard";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * The agent asks the user to share a folder of the computer: the folder,
 * the agent's reason, and the command that shares it, run on the computer,
 * with Copy; then "I've shared it" and "Not now", which share nothing.
 * Answered, it says how the request ended.
 */
let {
  chat,
  content,
}: {
  chat: string;
  content: Extract<BlockContent, { kind: "folder_request" }>;
} = $props();

const state = $derived(content.state);

function answer(allow: boolean) {
  dispatch({ kind: "approve", chat, call: content.call, allow });
}
</script>

{#if state.kind === "asked" || state.kind === "answering"}
  <section class="request" aria-labelledby="{content.call}-title">
    <header>
      <Icon name="folder" size={16} />
      <h3 id="{content.call}-title">
        Share <span class="path">{content.path}</span> for the agent to
        {content.change ? "read and change" : "read"}?
      </h3>
    </header>
    {#if content.why}
      <p class="why">The agent says: <q>{content.why}</q></p>
    {/if}
    {#if content.warning}
      <p class="warning"><Icon name="key" size={14} /> {content.warning}</p>
    {/if}
    <p class="run">On {content.computer}, run:</p>
    <div class="command">
      <code>{content.command}</code>
      <button
        type="button"
        class="ghost icon sm"
        aria-label="Copy the command"
        title="Copy"
        onclick={() => copyWithToast(content.command, "Command copied")}
      >
        <Icon name="copy" size={15} />
      </button>
    </div>
    {#if state.kind === "asked"}
      <div class="buttons">
        <button type="button" class="secondary sm" onclick={() => answer(false)}>
          Not now
        </button>
        <button type="button" class="sm" onclick={() => answer(true)}>
          I've shared the folder
        </button>
      </div>
    {:else}
      <p class="note" role="status">
        <Spinner size={12} />
        {state.allow ? "Checking…" : "Sending…"}
      </p>
    {/if}
  </section>
{:else}
  <p class="settled">
    {#if state.kind === "shared"}
      <Icon name="check" size={14} /> Shared
      <span class="path">{content.path}</span>
    {:else if state.kind === "not_shared"}
      <Icon name="x" size={14} /> Not shared yet
    {:else}
      <Icon name="x" size={14} /> Not now
    {/if}
  </p>
{/if}

<style>
  .request {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
  }

  header {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-strong);
  }

  h3 {
    min-width: 0;
    font-size: var(--fs-sm);
  }

  .path {
    overflow-wrap: anywhere;
  }

  .why,
  .run,
  .note {
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .warning {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--warn-text);
    font-size: var(--fs-sm);
  }

  .command {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  .command code {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .note {
    display: flex;
    gap: var(--space-2);
    align-items: center;
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    justify-content: flex-end;
  }

  .settled {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }
</style>
