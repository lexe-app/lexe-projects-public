<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, views } from "../lib/views.svelte";
import { copyWithToast } from "../ui/clipboard";
import Icon from "../ui/Icon.svelte";
import Branches from "./Branches.svelte";
import Markdown from "./Markdown.svelte";
import { markdownText } from "./markdown";
import { confirmPastEffects } from "./past";
import ReportReply from "./ReportReply.svelte";
import { REPORT } from "./report";

/**
 * A reply of the agent's. The last of a turn has its versions, Copy,
 * Regenerate (a new version), Fork (a new chat from here) and Report under
 * it; while it streams, only its versions.
 */
let {
  key,
  chat,
  content,
  running,
  endsTurn,
  effectsAfter,
}: {
  /** The chat block's key: see `Markdown`'s. */
  key: string;
  chat: string;
  content: Extract<BlockContent, { kind: "assistant" }>;
  /** A turn runs, which Regenerate waits for. */
  running: boolean;
  endsTurn: boolean;
  /** What the agent did after this, which these can't undo. */
  effectsAfter: () => string[];
} = $props();

/** The reply's model by its name, or its id if the provider's list lacks it. */
const model = $derived(
  views.models.find((m) => m.id === content.model)?.name ?? content.model,
);

/** The dialog on reporting the reply is open. */
let reporting = $state(false);

async function regenerate() {
  if (!(await confirmPastEffects("Regenerate", effectsAfter()))) return;
  dispatch({ kind: "regenerate", chat, node: content.node });
}

async function fork() {
  if (!(await confirmPastEffects("Fork", effectsAfter()))) return;
  dispatch({ kind: "fork", chat, node: content.node });
}
</script>

<div class="reply" aria-busy={content.streaming}>
  {#if content.markdown.length}
    <Markdown
      blocks={content.markdown}
      streaming={content.streaming}
      breaks
      {key}
    />
  {/if}
  {#if content.streaming}
    <span class="caret" aria-hidden="true"></span>
    {#if content.branches}
      <div class="actions">
        <Branches {chat} branches={content.branches} />
      </div>
    {/if}
  {:else if endsTurn}
    <div class="actions">
      {#if content.branches}<Branches {chat} branches={content.branches} />{/if}
      <button
        type="button"
        class="ghost icon sm"
        aria-label="Copy reply"
        title="Copy"
        onclick={() => copyWithToast(markdownText(content.markdown))}
      >
        <Icon name="copy" size={15} />
      </button>
      <button
        type="button"
        class="ghost icon sm"
        aria-label="Regenerate reply"
        title="Regenerate: write a new version"
        disabled={running}
        onclick={regenerate}
      >
        <Icon name="refresh" size={15} />
      </button>
      <button
        type="button"
        class="ghost icon sm"
        aria-label="Fork chat from here"
        title="Fork: a new chat from here"
        onclick={fork}
      >
        <Icon name="branch" size={15} />
      </button>
      <button
        type="button"
        class="ghost icon sm"
        aria-label={REPORT.action}
        title="Report"
        onclick={() => (reporting = true)}
      >
        <Icon name="flag" size={15} />
      </button>
      {#if model}<span class="model">{model}</span>{/if}
    </div>
  {/if}
  {#if reporting}
    <ReportReply node={content.node} onclose={() => (reporting = false)} />
  {/if}
</div>

<style>
  .reply {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  /* A blinking block at the end while it streams. */
  .caret {
    width: 0.5rem;
    height: 1.1rem;
    margin-top: calc(-1 * var(--space-1));
    border-radius: 2px;
    background: var(--text-muted);
    animation: blink 1s steps(2, start) infinite;
  }

  @keyframes blink {
    to {
      visibility: hidden;
    }
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 2px;
    margin-left: calc(-1 * var(--space-2));
  }

  .actions button {
    color: var(--text-muted);
  }

  .actions button:hover {
    color: var(--text-strong);
  }

  .model {
    margin-left: var(--space-2);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
</style>
