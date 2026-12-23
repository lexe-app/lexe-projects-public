<script lang="ts">
import { untrack } from "svelte";
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import Disclosure from "./Disclosure.svelte";
import ToolInput from "./ToolInput.svelte";
import { titleText } from "./tool";

/**
 * The agent asks to run a tool: what the call will do, as its tool says,
 * laid out as a small record, and its input; Allow or Deny, and for a
 * connector's tool Always allow, then the answer. A connector's call is
 * titled by its preview's first line, and keeps its input under Details.
 */
let {
  chat,
  content,
}: {
  chat: string;
  content: Extract<BlockContent, { kind: "approval" }>;
} = $props();

const state = $derived(content.state);
/**
 * What the call will do, while the card asks. Its first line names what the
 * call acts on, in place of the question's detail.
 */
const preview = $derived(state.kind === "answered" ? null : content.preview);
/** Whether the preview's first line shows, which a connector's title is. */
const named = $derived(!content.calls_connector);
/**
 * Whether a connector's call shows its input at first: where the card offers
 * no Always allow, or its preview doesn't show the whole input, as the card
 * first shows, so that it doesn't open as the user answers.
 */
const detailed = untrack(() => !content.always || !content.shows_input);

function answer(allow: boolean) {
  dispatch({ kind: "approve", chat, call: content.call, allow });
}

function alwaysAllow() {
  dispatch({ kind: "always_allow", chat, call: content.call });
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
          ? ` on ${state.by}`
          : ""}:
      {:else}
        Allow:
      {/if}
      {content.title.action}
      {#if content.title.detail && !preview}
        <span class="detail">{content.title.detail}</span>
      {/if}
    </h3>
  </header>
  {#if state.kind !== "answered"}
    {#if content.why}<p class="why">{content.why}</p>{/if}
    {#if preview && (named || preview.rows.length + preview.notes.length > 0)}
      <div class="preview">
        {#if named}
          <div class="summary">
            <p class="name">{preview.name}</p>
            {#if preview.detail}<p class="when">{preview.detail}</p>{/if}
          </div>
        {/if}
        {#if preview.rows.length > 0}
          <div class="rows">
            {#each preview.rows as row}
              {#if row.kind === "text"}
                <p class="text">{row.text}</p>
              {:else}
                <p class="entry">
                  <span class="label"
                    >{row.label}<span class="sr-only">:</span></span
                  >
                  {#if row.from === null}
                    <span class="to">{row.to}</span>
                  {:else}
                    <span class="change">
                      <span class="from"
                        ><span class="sr-only">{"from "}</span>{row.from}</span
                      >
                      <span class="to">
                        <span class="arrow"
                          ><Icon name="arrow-right" size={14} /></span
                        ><span class="sr-only">{"to "}</span>{row.to}
                      </span>
                    </span>
                  {/if}
                </p>
              {/if}
            {/each}
          </div>
        {/if}
        {#each preview.notes as note}
          <p class="callout notice" role="note">
            <Icon name="mail" size={16} />
            {note}
          </p>
        {/each}
      </div>
    {/if}
    {#if content.calls_connector}
      <Disclosure key="{content.call}-details" open={detailed}>
        {#snippet summary()}Details{/snippet}
        {@render input()}
      </Disclosure>
    {:else}
      {@render input()}
    {/if}
  {/if}
  {#if state.kind === "asked"}
    <div class="buttons">
      <button type="button" class="secondary sm" onclick={() => answer(false)}>
        <Icon name="x" size={14} stroke={2.75} />
        Deny
      </button>
      {#if content.always}
        <button type="button" class="secondary sm" onclick={alwaysAllow}>
          Always allow
        </button>
      {/if}
      <button type="button" class="sm" onclick={() => answer(true)}>
        <Icon name="check" size={14} stroke={2.75} />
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

{#snippet input()}
  <div class="input"><ToolInput input={content.input} /></div>
{/snippet}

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

  /* A connector's tool title can be one long word. */
  h3 {
    min-width: 0;
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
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

  /* What the call will do, as a small record: what it acts on, then a row
   * for each thing it does, then each note. */
  .preview {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    color: var(--text-strong);
    overflow-wrap: anywhere;
  }

  /* The record is a section of its own, not more of why. */
  .why + .preview {
    margin-top: 0;
  }

  .name {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
    line-height: 1.4;
  }

  .when {
    color: var(--text-muted);
  }

  /* Right under the question, the name reads as its heading's second line,
   * and the detail as a subtitle, a little farther from the name. */
  header + .preview:has(.name) {
    margin-top: calc(-1 * var(--space-3));
  }

  header + .preview .when {
    margin-top: 2px;
  }

  /* Labels in a column of their own, as a tool's input shows its
   * arguments, up to a share of the width past which a label wraps; a gap
   * between rows so that a wrapped row doesn't read as two. */
  .rows {
    display: grid;
    grid-template-columns: fit-content(40%) minmax(0, 1fr);
    gap: var(--space-2) var(--space-4);
  }

  .entry {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
  }

  .text {
    grid-column: 1 / -1;
  }

  .label {
    color: var(--text-muted);
    font-weight: var(--fw-label);
  }

  /* A change: what it was, quieter, then an arrow and what it becomes.
   * Where both don't fit on a line, the second goes under. */
  .change {
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--space-2);
    min-width: 0;
  }

  .from {
    color: var(--text-muted);
  }

  .change .to {
    display: flex;
    gap: var(--space-1);
    min-width: 0;
    font-weight: var(--fw-label);
  }

  .arrow {
    display: flex;
    flex: none;
    align-items: center;
    height: 1lh;
    color: var(--text-muted);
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

  /* Three of them wrap on a narrow phone. */
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    justify-content: flex-end;
  }

  .buttons button {
    gap: var(--space-1);
    min-width: 5.5rem;
  }
</style>
