<script lang="ts">
import type { BlockContent, PreviewRow } from "../../wasm/lexe_bot_wasm.js";
import { SHARE_DOCUMENT } from "../lib/blocks";
import { dispatch } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import DisclosureToggle from "./DisclosureToggle.svelte";
import { expanded } from "./expanded.svelte";
import PreviewNote from "./PreviewNote.svelte";
import ToolInput from "./ToolInput.svelte";
import { titleText } from "./tool";

/**
 * The agent asks to run a tool: what the call will do, as its tool says,
 * laid out as a small record, and its input; Allow or Deny, and for a
 * connector's tool Always allow, then the answer. An event shows as its
 * calendar entry. A connector's call is titled by its preview's first line.
 * Both show the input only once the user opens Details, which shares the
 * buttons' row, under the input.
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
/** Whether the card shows an event, as its calendar entry. */
const event = $derived(preview !== null && preview.subject !== "other");
const sharing = $derived(content.name === SHARE_DOCUMENT);
/** A connector or share already uses the preview's name as its title. */
const named = $derived(!content.calls_connector && !sharing);
// The preview asks permission. “Sharing” would suggest it had begun.
const action = $derived(
  sharing && preview ? preview.name : content.title.action,
);
/** Whether the input shows only under Details. */
const hasDetails = $derived(
  content.calls_connector || event || (sharing && !!preview),
);
const inputId = $props.id();
const detailsKey = $derived(`${content.call}-details`);
const detailsShown = $derived(expanded.get(detailsKey) ?? false);

function answer(allow: boolean) {
  dispatch({ kind: "approve", chat, call: content.call, allow });
}

function alwaysAllow() {
  dispatch({ kind: "always_allow", chat, call: content.call });
}
</script>

<section
  class={["approval", state.kind]}
  aria-label="Approval: {sharing ? action : titleText(content.title)}"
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
      {action}
      {#if content.title.detail && !preview}
        <span class="detail">{content.title.detail}</span>
      {/if}
    </h3>
  </header>
  {#if state.kind !== "answered"}
    {#if sharing && !preview}
      <p class="why">Anyone with the link can read this copy.</p>
    {/if}
    {#if content.why}<p class="why">{content.why}</p>{/if}
    {#if preview && event}
      {@const adds = preview.subject === "added_event"}
      <div class="record">
        <div class="card event">
          <span class="calendar"><Icon name="calendar" size={18} /></span>
          <div class="about">
            <p class="name">{preview.name}</p>
            {#if preview.detail}<p class="when">{preview.detail}</p>{/if}
            {#if adds && preview.rows.length > 0}
              {@render rows(preview.rows)}
            {/if}
          </div>
        </div>
        {#if !adds && preview.rows.length > 0}
          <div>
            {#if preview.subject === "changed_event"}
              <p class="caption">Changes</p>
            {/if}
            <div class="card ruled">{@render rows(preview.rows)}</div>
          </div>
        {/if}
        {#each preview.notes as note}
          <PreviewNote {note} />
        {/each}
      </div>
    {:else if preview && (named || preview.rows.length + preview.notes.length > 0)}
      <div class="preview">
        {#if named}
          <div class="summary">
            <p class="name">{preview.name}</p>
            {#if preview.detail}<p class="when">{preview.detail}</p>{/if}
          </div>
        {/if}
        {#if preview.rows.length > 0}
          {@render rows(preview.rows)}
        {/if}
        {#each preview.notes as note}
          <PreviewNote {note} />
        {/each}
      </div>
    {/if}
    {#if !hasDetails || detailsShown}
      <div id={inputId} class="input"><ToolInput input={content.input} /></div>
    {/if}
    <div class="answer">
      {#if hasDetails}
        <DisclosureToggle
          key={detailsKey}
          shown={detailsShown}
          controls={inputId}
          up
        >
          Details
        </DisclosureToggle>
      {/if}
      {#if state.kind === "asked"}
        <div class="buttons">
          <button
            type="button"
            class="secondary sm"
            onclick={() => answer(false)}
          >
            Deny
          </button>
          {#if content.always && !sharing}
            <button
              type="button"
              class="secondary sm always"
              onclick={alwaysAllow}
            >
              Always allow
            </button>
          {/if}
          <button type="button" class="sm" onclick={() => answer(true)}>
            Allow
          </button>
        </div>
      {:else}
        <p class="note" role="status">
          <Spinner size={12} />
          {state.allow ? "Allowing…" : "Denying…"}
        </p>
      {/if}
    </div>
  {/if}
</section>

{#snippet rows(list: PreviewRow[])}
  <div class="rows">
    {#each list as row}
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
    background: var(--warn-card);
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

  /* An event as its calendar entry, in a card of its own on the approval's
   * tinted ground, then what the call does to it, then each note. As wide as
   * the approval, as a phone has no room for an indent and a card's padding. */
  .record {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    color: var(--text-strong);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  /* The notes' icons and text in line with the event's. */
  .record > :global(.callout) {
    gap: calc(var(--space-3) + 2px);
    padding-inline: var(--space-3);
  }

  .record .rows {
    column-gap: var(--space-3);
  }

  .card {
    overflow: hidden;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .event {
    display: flex;
    gap: var(--space-3);
    padding: var(--space-3);
  }

  /* As tall as the name's line, which it stands beside. */
  .calendar {
    display: flex;
    flex: none;
    align-items: center;
    height: calc(1.4 * var(--fs-base));
    color: var(--text-muted);
  }

  .about {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .about .rows {
    margin-top: var(--space-2);
  }

  /* What the call does to the event, in a second card, a line between each
   * two rows. */
  .caption {
    margin-bottom: var(--space-1);
    padding-left: calc(var(--space-3) + 1px);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
  }

  .ruled .rows {
    row-gap: 0;
  }

  .ruled :is(.entry, .text) {
    padding: var(--space-2) var(--space-3);
  }

  .ruled :is(.entry, .text) + :is(.entry, .text) {
    border-top: 1px solid var(--border);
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

  /* Details at the left, and at the right the buttons, or the note while
   * the card answers. The buttons narrow to their words to fit beside
   * Details, and go under it where even so they don't. */
  .answer {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: center;
    justify-content: space-between;
  }

  .buttons {
    display: flex;
    flex: 1 0 auto;
    max-width: 100%;
    flex-wrap: wrap;
    gap: var(--space-2);
    justify-content: flex-end;
  }

  /* From its word's width up to one width for both, where there is room. */
  .buttons button {
    flex: 1 0 auto;
    max-width: 5.5rem;
  }

  .buttons .always {
    flex-grow: 0;
    max-width: none;
  }
</style>
