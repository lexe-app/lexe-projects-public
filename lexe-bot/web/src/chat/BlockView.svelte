<script lang="ts">
import type { Block, CostView } from "../../wasm/lexe_bot_wasm.js";
import ConnectorOfferCard from "../connections/ConnectorOfferCard.svelte";
import OfferCard from "../connections/OfferCard.svelte";
import type { Answer } from "../lib/blocks";
import { chatPath, followLink } from "../lib/router.svelte";
import { dispatch, views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import Approval from "./Approval.svelte";
import { byKind } from "./attached";
import Branches from "./Branches.svelte";
import Bubble from "./Bubble.svelte";
import CostSplit from "./CostSplit.svelte";
import Disclosure from "./Disclosure.svelte";
import FolderRequestCard from "./FolderRequestCard.svelte";
import { fileLinks } from "./fileLinks";
import HandOverCard from "./HandOverCard.svelte";
import Markdown from "./Markdown.svelte";
import MessageFiles from "./MessageFiles.svelte";
import MessagePictures from "./MessagePictures.svelte";
import OrderCard from "./OrderCard.svelte";
import PicturesCard from "./PicturesCard.svelte";
import PlacesCard from "./PlacesCard.svelte";
import ProductsCard from "./ProductsCard.svelte";
import { confirmPastEffects } from "./past";
import QuestionCard from "./QuestionCard.svelte";
import Reply from "./Reply.svelte";
import {
  CUT_OFF_NOTE,
  continueWait,
  NO_ANSWER,
  SENDING,
  type SendWait,
} from "./run";
import Thought from "./Thought.svelte";
import ToolCall from "./ToolCall.svelte";
import ToolInput from "./ToolInput.svelte";
import TurnCost, { splitShown } from "./TurnCost.svelte";
import UserMessage from "./UserMessage.svelte";

/**
 * One block of a chat, by its kind. A message that a turn's Continue sent for
 * the user shows only what holds it, and once sent only its versions; one
 * with neither (`showsNothing`) isn't for this to draw.
 */
let {
  block,
  chat,
  running,
  sending = SENDING,
  endsTurn,
  lastReply = false,
  cost = null,
  effectsAfter,
  effectsAfterMessage,
  answer,
  turnMessage = null,
  oncontinue = null,
  sends = true,
  incognito = false,
  onanswer,
}: {
  block: Block;
  chat: string;
  /** A turn runs in the chat. */
  running: boolean;
  /** For a message waiting to be sent: what it waits for, if anything. */
  sending?: SendWait | null;
  /** It is the last of its turn, which a reply's actions go under. */
  endsTurn: boolean;
  /**
   * Its actions always show: it is the chat's last reply, or the last of a
   * turn that ended cut off.
   */
  lastReply?: boolean;
  /**
   * For a turn's last reply, or the end of one cut off with no reply: what
   * its request cost, if no steps show it.
   */
  cost?: CostView | null;
  /** What the agent did after this block, which a rewind can't undo. */
  effectsAfter: () => string[];
  /**
   * What the agent did after this block's turn's message, which running the
   * turn again can't undo.
   */
  effectsAfterMessage: () => string[];
  /** For a tool call: the user's answer to its approval, once given. */
  answer?: Answer;
  /** For a turn's end that ends the chat: the message to run it again from. */
  turnMessage?: string | null;
  /**
   * For a turn stopped at its bound, or cut off, that ends the chat: goes on
   * from it.
   */
  oncontinue?: (() => void) | null;
  /**
   * A message may be sent: not while the free tier's limit stands in the
   * chat box's place, when what would send one is hidden or disabled.
   */
  sends?: boolean;
  /** The chat is incognito, which no action goes back in, forks or reports. */
  incognito?: boolean;
  /** Takes a card's answer, in place of a message sent as it is. */
  onanswer?: (text: string) => void;
} = $props();

const content = $derived(block.content);

const home = $derived(views.chat?.home);
const sharesSnapshots = $derived(
  views.chat?.id === chat &&
    views.homes.some((h) => h.id === home && h.shares_snapshots),
);
const here = $derived(chatPath(chat, block.key));
/**
 * How the block's links to files open: on the chat's home, with the way back
 * to the block. It stays the same as the block streams, so that its markdown
 * keeps what it drew.
 */
const files = $derived(home ? fileLinks(home, here) : undefined);

/** Runs a failed turn again from its message, as a new branch. */
async function tryAgain() {
  const node = turnMessage;
  if (!node) return;
  if (!(await confirmPastEffects("Regenerate", effectsAfterMessage()))) return;
  dispatch({ kind: "regenerate", chat, node });
}

/**
 * Set once Continue is pressed, so that a second press, before the send
 * takes the note off the chat's end, sends nothing.
 */
let continued = $state(false);

function goOn() {
  if (continued) return;
  continued = true;
  oncontinue?.();
}
</script>

<div class="block {content.kind}">
  {#if content.kind === "user"}
    {#if !content.continues}
      <UserMessage
        key={block.key}
        {chat}
        {content}
        {effectsAfter}
        {sends}
        {sharesSnapshots}
        {incognito}
      />
    {:else if content.branches}
      <div class="versions">
        <Branches {chat} branches={content.branches} />
      </div>
    {/if}
  {:else if content.kind === "pending_send"}
    {@const attached = byKind(content.attachments)}
    {@const wait = content.continues ? continueWait(sending) : sending}
    <div class={["pending", content.continues && "continues"]}>
      {#if attached.pictures.length}
        <MessagePictures key={block.key} files={attached.pictures} />
      {/if}
      {#if content.text && !content.continues}
        <Bubble
          key={block.key}
          text={content.text}
          blocks={content.shown}
        />
      {/if}
      {#if attached.others.length}<MessageFiles files={attached.others} />{/if}
      {#if wait}
        <span class="status">
          {#if wait.busy}<Spinner size={10} />{/if}
          {wait.label}
        </span>
      {/if}
    </div>
  {:else if content.kind === "assistant"}
    <Reply
      key={block.key}
      {chat}
      {content}
      {endsTurn}
      last={lastReply}
      {cost}
      {files}
      {effectsAfter}
      {effectsAfterMessage}
      {sends}
      {sharesSnapshots}
      {incognito}
    />
  {:else if content.kind === "reasoning"}
    <Disclosure key={block.key}>
      {#snippet summary()}
        {#if content.streaming}
          <span class="shimmer">Thinking…</span>
        {:else}
          Reasoning
        {/if}
      {/snippet}
      <Thought
        blocks={content.markdown}
        streaming={content.streaming}
        {files}
        key={block.key}
      />
    </Disclosure>
    <!-- A turn that shows only a thought has its versions under it. -->
    {#if content.branches}<Branches {chat} branches={content.branches} />{/if}
  {:else if content.kind === "tool_call"}
    <ToolCall key={block.key} {chat} {content} {answer} />
  {:else if content.kind === "approval"}
    <Approval {chat} {content} />
  {:else if content.kind === "offer"}
    <OfferCard {chat} {content} />
  {:else if content.kind === "connector_offer"}
    <ConnectorOfferCard {chat} {content} />
  {:else if content.kind === "folder_request"}
    <FolderRequestCard {chat} {content} />
  {:else if content.kind === "question"}
    <QuestionCard
      {chat}
      question={content.question}
      options={content.options}
      status={content.state}
      {running}
      {sends}
      {onanswer}
    />
  {:else if content.kind === "hand_over"}
    <HandOverCard {chat} {content} {running} {sends} {onanswer} />
  {:else if content.kind === "pictures"}
    <PicturesCard {content} />
  {:else if content.kind === "products"}
    <ProductsCard {content} />
  {:else if content.kind === "places"}
    <PlacesCard {content} />
  {:else if content.kind === "order"}
    <OrderCard {content} />
  {:else if content.kind === "summary"}
    <Disclosure key={block.key}>
      {#snippet summary()}
        Earlier messages, summarized
      {/snippet}
      <div class="aside">
        <Markdown blocks={content.markdown} breaks {files} key={block.key} />
      </div>
    </Disclosure>
  {:else if content.kind === "effect"}
    <Disclosure key={block.key}>
      {#snippet summary()}
        <Icon name="zap" size={15} />
        <span class="effect-what">{content.what}</span>
      {/snippet}
      <div class="detail"><ToolInput input={content.detail} /></div>
    </Disclosure>
  {:else if content.kind === "turn_end"}
    {#if content.outcome.kind === "stopped"}
      <p class="stopped">Stopped</p>
    {:else if content.outcome.kind === "steps" || content.outcome.kind === "cut"}
      <div class="steps">
        <div class="note">
          <p class="stopped">
            {content.outcome.kind === "steps"
              ? `Stopped after ${content.outcome.steps} steps.`
              : CUT_OFF_NOTE}
          </p>
          {#if cost}
            <TurnCost key={block.key} />
            {#if splitShown(block.key)}<CostSplit {cost} />{/if}
          {/if}
        </div>
        {#if oncontinue}
          <div class="go">
            <button
              type="button"
              class="secondary sm"
              disabled={continued || !sends}
              onclick={goOn}
            >
              Continue
            </button>
          </div>
        {/if}
      </div>
    {:else if content.outcome.kind === "no_credit"}
      <div class="callout bad" role="note">
        <Icon name="alert" size={16} />
        <p>
          {content.outcome.message}
          <a href="/credits" onclick={(e) => followLink(e, "/credits")}>
            See your credit
          </a>
        </p>
      </div>
    {:else}
      <div class="callout bad" role="note">
        <Icon name="alert" size={16} />
        <p>
          {content.outcome.kind === "no_answer"
            ? NO_ANSWER
            : content.outcome.message}
        </p>
        {#if turnMessage && sends}
          <button type="button" class="secondary sm" onclick={tryAgain}>
            Try again
          </button>
        {/if}
      </div>
    {/if}
    <!-- A turn that shows no reply or call has its versions here. -->
    {#if content.branches}<Branches {chat} branches={content.branches} />{/if}
  {/if}
</div>

<style>
  .block {
    width: 100%;
    max-width: var(--w-chat);
    margin: 0 auto;
    padding: 0 var(--gutter) var(--space-5);
  }

  /* A reply sits close under its reasoning and calls; a message's actions
   * row makes its own space. */
  .block:is(.reasoning, .tool_call, .effect, .summary) {
    padding-bottom: var(--space-2);
  }

  .block.user {
    padding-bottom: var(--space-3);
  }

  /* Where a message's own actions have them. */
  .versions {
    display: flex;
    justify-content: flex-end;
  }

  .pending {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: var(--space-1);
  }

  /* What holds it, on the side of the reply it goes on from. */
  .pending.continues {
    align-items: flex-start;
  }

  .pending :global(.bubble) {
    opacity: 0.7;
  }

  .status {
    display: inline-flex;
    gap: var(--space-1);
    align-items: center;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .aside {
    padding-left: var(--space-4);
    border-left: 2px solid var(--border);
  }

  .aside :global(.md) {
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  /* As quiet as a call's action. */
  .effect-what {
    color: var(--text-2);
  }

  :global(.toggle:hover) .effect-what {
    color: var(--text-strong);
  }

  .detail {
    border-radius: var(--radius);
    background: var(--chat-fill);
  }

  .stopped {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  /* Continue, a small button 2rem tall, stands past its line by `--over`,
   * above and below. The room above it stays once it goes, and the gap
   * between rows leaves it clear of the note it wraps under. */
  .steps {
    --over: calc((2rem - 1lh) / 2);
    display: flex;
    flex-wrap: wrap;
    gap: calc(var(--space-4) + var(--over)) var(--space-3);
    align-items: flex-start;
    padding-top: var(--over);
    font-size: var(--fs-sm);
  }

  /* As tall as a line of the words, which Continue is centered on, so that
   * they stay where they are as it goes. */
  .go {
    display: flex;
    align-items: center;
    height: 1lh;
  }

  /* The words, and under them what the turn cost. */
  .note {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    align-items: flex-start;
  }

  .callout button {
    flex: none;
    margin: calc(-1 * var(--space-1)) 0 calc(-1 * var(--space-1)) auto;
  }

  .stopped::before {
    content: "■ ";
    font-size: 0.7em;
    vertical-align: 0.15em;
  }
</style>
