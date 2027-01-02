<script lang="ts">
import type { BlockContent, CostView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, views } from "../lib/views.svelte";
import { copyWithToast } from "../ui/clipboard";
import Icon from "../ui/Icon.svelte";
import Menu from "../ui/Menu.svelte";
import Branches from "./Branches.svelte";
import CostSplit from "./CostSplit.svelte";
import Markdown from "./Markdown.svelte";
import { type FileLinks, markdownText } from "./markdown";
import { confirmPastEffects } from "./past";
import ReportReply from "./ReportReply.svelte";
import { REPORT } from "./report";
import { tapsActions } from "./reveal";
import SnapshotAction from "./SnapshotAction.svelte";
import TurnCost, { splitShown } from "./TurnCost.svelte";

/**
 * A reply of the agent's. The last of a turn has its versions, Copy,
 * Regenerate (a new version of the turn) while a message may be sent, a
 * menu of Fork (a new chat from
 * here) and Report, and the model and what the request cost under it; while
 * it streams, only its versions. The actions show on hover, focus or a tap,
 * while the menu is open, and always if `last` or with versions. The cost
 * opens to its split if the request made web searches. In an incognito chat
 * the one action is Copy.
 */
let {
  key,
  chat,
  content,
  endsTurn,
  last = false,
  cost = null,
  files,
  effectsAfter,
  effectsAfterMessage,
  sends = true,
  sharesSnapshots = false,
  incognito = false,
}: {
  /** The chat block's key: see `Markdown`'s. */
  key: string;
  chat: string;
  content: Extract<BlockContent, { kind: "assistant" }>;
  endsTurn: boolean;
  /** Its actions always show: `BlockView`'s `lastReply`. */
  last?: boolean;
  /** What the request cost, which its steps don't show. */
  cost?: CostView | null;
  /** As `Markdown` takes it. */
  files?: FileLinks;
  /** What the agent did after this, which a fork leaves behind. */
  effectsAfter: () => string[];
  /** What the agent did after its turn's message: Regenerate can't undo it. */
  effectsAfterMessage: () => string[];
  /** A message may be sent, which Regenerate does. */
  sends?: boolean;
  sharesSnapshots?: boolean;
  incognito?: boolean;
} = $props();

/**
 * The reply's model by its name, or its id if the provider's list lacks it;
 * none if the chat is set to it.
 */
const model = $derived(
  content.model === views.chat?.model
    ? null
    : (views.models.find((m) => m.id === content.model)?.name ??
        content.model),
);
const shareable = $derived(sharesSnapshots && content.markdown.length > 0);

/** The dialog on reporting the reply is open. */
let reporting = $state(false);
/** A tap showed the actions. */
let tapped = $state(false);

function tap(e: MouseEvent) {
  if (tapsActions(e)) tapped = !tapped;
}

async function regenerate() {
  if (!(await confirmPastEffects("Regenerate", effectsAfterMessage()))) {
    return;
  }
  dispatch({ kind: "regenerate", chat, node: content.node });
}

async function fork() {
  if (!(await confirmPastEffects("Start a new chat", effectsAfter()))) return;
  dispatch({ kind: "fork", chat, node: content.node });
}
</script>

<!-- A tap is a touch screen's hover; a key reaches each action itself. -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<!-- biome-ignore lint/a11y/noStaticElementInteractions: as above. -->
<div class="reply" aria-busy={content.streaming} onclick={tap}>
  {#if content.markdown.length}
    <Markdown
      blocks={content.markdown}
      streaming={content.streaming}
      breaks
      {files}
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
  {:else if endsTurn || shareable}
    <div class={["actions", (last || tapped || content.branches) && "shown"]}>
      {#if content.branches}<Branches {chat} branches={content.branches} />{/if}
      {#if endsTurn}
        <button
          type="button"
          class="ghost icon sm"
          aria-label="Copy reply"
          title="Copy"
          onclick={() =>
            copyWithToast(markdownText(content.markdown), "Reply copied")}
        >
          <Icon name="copy" size={15} />
        </button>
      {/if}
      {#if endsTurn && sends && !incognito}
        <button
          type="button"
          class="ghost icon sm"
          aria-label="Regenerate reply"
          title="Regenerate reply"
          onclick={regenerate}
        >
          <Icon name="refresh" size={15} />
        </button>
      {/if}
      {#if !incognito}
        <Menu
          label="More for this reply"
          triggerClass="ghost icon sm"
          align="start"
        >
          {#snippet trigger()}<Icon name="more" size={15} />{/snippet}
          {#if endsTurn}
            <button type="button" role="menuitem" onclick={fork}>
              <Icon name="branch" size={16} />
              New chat from here
            </button>
            <button
              type="button"
              role="menuitem"
              onclick={() => (reporting = true)}
            >
              <Icon name="flag" size={16} />
              {REPORT.action}
            </button>
          {/if}
          {#if shareable}
            <SnapshotAction {chat} node={content.node} />
          {/if}
        </Menu>
      {/if}
      {#if endsTurn && model}
        <span class="model">{model}</span>
      {/if}
      {#if endsTurn && cost}
        <TurnCost {key} />
      {/if}
    </div>
    {#if cost && splitShown(key)}<CostSplit {cost} />{/if}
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
    flex-wrap: wrap;
    align-items: center;
    gap: 2px;
    margin-left: calc(-1 * var(--space-2));
    transition: opacity var(--dur-fast) var(--ease);
  }

  /* Hidden, they still take the keys and a screen reader, but no taps. */
  .actions:not(.shown, :focus-within, :has(:global([aria-expanded="true"]))) {
    opacity: 0;
    pointer-events: none;
  }

  @media (hover: hover) {
    .reply:hover .actions {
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

  .model,
  .actions :global(.cost) {
    margin-left: var(--space-2);
  }

  .model {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
</style>
