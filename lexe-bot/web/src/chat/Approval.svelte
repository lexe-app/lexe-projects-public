<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import ToolInput from "./ToolInput.svelte";
import { titleText } from "./tool";

/**
 * The agent asks to run a tool: what the call will do, as its tool says,
 * and its input; Allow or Deny, then the answer.
 */
let {
  chat,
  content,
}: {
  chat: string;
  content: Extract<BlockContent, { kind: "approval" }>;
} = $props();

const state = $derived(content.state);

function answer(allow: boolean) {
  dispatch({ kind: "approve", chat, call: content.call, allow });
}
</script>

<section
  class={["approval", state.kind]}
  aria-label="Approval: {titleText(content.title)}"
>
  <header>
    <Icon
      name={state.kind !== "answered" ? "alert" : state.allow ? "check" : "x"}
      size={16}
    />
    <h3>
      {#if state.kind === "answered"}
        {state.allow ? "Allowed" : "Denied"}{state.by
          ? ` from ${state.by}`
          : ""}:
      {:else}
        Allow:
      {/if}
      {content.title.action}
      {#if content.title.detail}
        <span class="detail">{content.title.detail}</span>
      {/if}
    </h3>
  </header>
  {#if state.kind !== "answered"}
    {#if content.why}<p class="why">{content.why}</p>{/if}
    {#if content.preview.length > 0}
      <div class="preview">
        {#each content.preview as line}<p>{line}</p>{/each}
      </div>
    {/if}
    <div class="input"><ToolInput input={content.input} /></div>
  {/if}
  {#if state.kind === "asked"}
    {#if state.signed}
      <p class="note">
        <Icon name="key" size={14} /> Your answer is signed on this device.
      </p>
    {/if}
    <div class="buttons">
      <button type="button" class="secondary sm" onclick={() => answer(false)}>
        Deny
      </button>
      <button type="button" class="sm" onclick={() => answer(true)}>
        Allow
      </button>
    </div>
  {:else if state.kind === "answering"}
    <p class="note" role="status">
      <Spinner size={12} />
      {state.allow ? "Allowing…" : "Denying…"}
    </p>
  {/if}
</section>

<style>
  .approval {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
  }

  .approval.asked {
    border-color: color-mix(in srgb, var(--warn-text) 45%, transparent);
    background: var(--warn-soft);
  }

  .approval.answered {
    border-color: var(--border);
    box-shadow: none;
  }

  header {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-strong);
  }

  .asked header > :global(svg) {
    color: var(--warn-text);
  }

  h3 {
    min-width: 0;
    font-size: var(--fs-sm);
  }

  .detail {
    color: var(--text-muted);
    font-weight: 400;
    overflow-wrap: anywhere;
  }

  /* Under the question, past its icon. */
  .why,
  .preview {
    margin-top: calc(-1 * var(--space-2));
    padding-left: calc(16px + var(--space-2));
    font-size: var(--fs-sm);
  }

  .why {
    color: var(--text-2);
  }

  /* What the call will do reads as part of the question, with a gap
   * between its lines so that a wrapped row doesn't read as a line. */
  .preview {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    color: var(--text-strong);
    overflow-wrap: anywhere;
  }

  .input {
    max-height: 20rem;
    overflow: auto;
    border-radius: var(--radius);
    background: var(--surface);
  }

  .answered {
    padding-block: var(--space-3);
  }

  .note {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    justify-content: flex-end;
  }

  .buttons button {
    min-width: 5.5rem;
  }
</style>
