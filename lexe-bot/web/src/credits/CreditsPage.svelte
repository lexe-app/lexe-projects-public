<script lang="ts">
import { onMount, type Snippet, tick } from "svelte";
import { hasPrices } from "../lib/models";
import { dispatch, views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import FollowStripe from "./FollowStripe.svelte";
import {
  entryAmount,
  entryLabel,
  entryWhen,
  FIRST_ENTRIES,
  historyState,
  kindsNote,
} from "./history";
import MethodsPanel from "./MethodsPanel.svelte";
import ModelPrices from "./ModelPrices.svelte";
import PlanPanel from "./PlanPanel.svelte";
import { creditWorth, summary } from "./summary";

/**
 * The account's credit: what it may spend, its plan and balance, the
 * models' prices, and its history, newest first, which the page reads as it
 * shows, a page at a time, showing its first few entries until asked for
 * more. Every amount is the core's words.
 */
let {
  menuButton,
}: {
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
} = $props();

/** The rows a first page's placeholder shows. */
const SKELETON_ROWS = Array.from({ length: FIRST_ENTRIES }, (_, i) => i);

const history = $derived(views.creditHistory);
/** As the history's first page said it, or the account since. */
const credits = $derived(history?.credits ?? views.credits);
const shown = $derived(historyState(history));
/** Whether "Load more" was pressed, so that every entry read shows. */
let expanded = $state(false);
const entries = $derived(
  expanded
    ? (history?.entries ?? [])
    : (history?.entries.slice(0, FIRST_ENTRIES) ?? []),
);
/** Entries were read that don't show yet. */
const folded = $derived(entries.length < (history?.entries.length ?? 0));
/**
 * The read asked for last, which shows busy while it runs: the first page,
 * as the page opens or on "Refresh", or the next.
 */
let asked = $state<"more" | "refresh">("refresh");
const busy = $derived(history?.loading ? asked : null);
/** The next page failed, which the button at the end reads again. */
const moreFailed = $derived(!!history?.error && asked === "more");
let historyTitle = $state<HTMLElement>();
/** The control that asked for the read under way, which may go as it ends. */
let pressed: HTMLElement | null = null;

onMount(() => dispatch({ kind: "open_credits" }));

// Focus that went with the control a read replaced goes to the history.
$effect(() => {
  if (history?.loading) return;
  if (pressed && !pressed.isConnected) historyTitle?.focus();
  pressed = null;
});

/** Reads a page, unless one is on its way; its buttons stay focusable. */
function read(kind: "more" | "refresh", button: HTMLElement) {
  if (history?.loading) return;
  asked = kind;
  pressed = button;
  dispatch({ kind: kind === "more" ? "more_credits" : "refresh_credits" });
}

/** Shows the rest of what was read, or with nothing left, reads a page. */
async function more(button: HTMLElement) {
  if (!folded) return read("more", button);
  expanded = true;
  await tick();
  // The button went, as there is no next page.
  if (!button.isConnected) historyTitle?.focus();
}
</script>

{#snippet failed()}
  <div class="callout bad failed" role="alert">
    <Icon name="alert" size={16} />
    <p>{history?.error?.message}</p>
    <button
      type="button"
      class="secondary sm"
      onclick={(e) => read("refresh", e.currentTarget)}
    >
      Try again
    </button>
  </div>
{/snippet}

<div class="credits">
  <header class="credits-head">
    {@render menuButton?.()}
    <h1>Credits</h1>
  </header>

  <div class="sections credit-cards">
    {#if credits}
      {@const top = summary(credits)}
      <div class="summary">
        {#if top.kind === "free"}
          {#if top.lead}<p class="lead">{top.lead}</p>{/if}
          {#if top.trial}<p class="from">{top.trial}</p>{/if}
        {:else if top.kind === "out"}
          <div class="callout bad" role="note">
            <Icon name="alert" size={16} />
            <p>{top.why}</p>
          </div>
        {:else}
          <p class="balance">{top.left}</p>
          {#if top.from}<p class="from">{top.from}</p>{/if}
        {/if}
        <p class="worth">{creditWorth()}</p>
      </div>
      <FollowStripe {credits} />
      <PlanPanel {credits} />
      <MethodsPanel {credits} />
      {#if hasPrices(views.models)}
        <section class="card" aria-labelledby="prices-title">
          <ModelPrices id="prices-title" models={views.models} />
        </section>
      {/if}
    {:else}
      <section class="card" aria-label="Credits">
        <p class="balance placeholder" aria-busy="true">
          <span class="sr-only">Loading</span>
        </p>
      </section>
    {/if}

    <section class="history" aria-labelledby="history-title">
      <div class="history-head">
        <h2 id="history-title" tabindex="-1" bind:this={historyTitle}>
          History
        </h2>
        {#if shown === "entries"}
          <button
            type="button"
            class="secondary sm"
            aria-disabled={!!busy}
            onclick={(e) => read("refresh", e.currentTarget)}
          >
            {#if busy === "refresh"}<Spinner size={14} />{/if}
            Refresh
          </button>
        {/if}
      </div>
      <p class="kinds">{kindsNote(credits?.offer.search_price ?? null)}</p>

      {#if shown === "loading"}
        <ul class="entries" aria-busy="true" aria-label="Loading the history">
          {#each SKELETON_ROWS as row (row)}
            <li class="entry skeleton" aria-hidden="true">
              <span></span><span></span>
            </li>
          {/each}
        </ul>
      {:else if shown === "failed"}
        {@render failed()}
      {:else if shown === "empty"}
        <p class="none">No charges or payments yet</p>
      {:else if history}
        {#if history.error && asked === "refresh"}
          {@render failed()}
        {/if}
        <ul class="entries" aria-labelledby="history-title">
          {#each entries as entry, i (i)}
            {@const { amount, paid, under } = entryAmount(entry)}
            <li class="entry">
              <div class="what">
                <span class="kind">{entryLabel(entry)}</span>
                {#if entry.note}<span class="note">{entry.note}</span>{/if}
                <span class="when">{entryWhen(entry)}</span>
              </div>
              <div class="money">
                <span class={["amount", entry.micro > 0 && "credit"]}>
                  {amount}
                  {#if paid}<span class="paid">{paid}</span>{/if}
                </span>
                {#if under}<span class="under">{under}</span>{/if}
              </div>
            </li>
          {/each}
        </ul>
        {#if moreFailed}
          <div class="callout bad" role="alert">
            <Icon name="alert" size={16} />
            <p>{history.error?.message}</p>
          </div>
        {/if}
        <!-- One button for both, so that focus stays on it. -->
        {#if folded || history.more || moreFailed}
          <button
            type="button"
            class="secondary more"
            aria-disabled={!!busy}
            onclick={(e) => more(e.currentTarget)}
          >
            {#if busy === "more"}<Spinner size={14} />{/if}
            {moreFailed ? "Try again" : "Load more"}
          </button>
        {/if}
      {/if}
    </section>
  </div>
</div>

<style>
  .credits {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow-y: auto;
  }

  .credits-head {
    display: flex;
    flex: none;
    gap: var(--space-2);
    align-items: center;
    height: 3.5rem;
    padding: 0 var(--space-5);
  }

  .credits-head h1 {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .sections {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    width: 100%;
    max-width: 40rem;
    margin: 0 auto;
    padding: var(--space-4) var(--gutter) var(--space-12);
  }

  .sections :global(.balance) {
    color: var(--text-strong);
    font-size: var(--fs-2xl);
    font-weight: var(--fw-strong);
    font-variant-numeric: tabular-nums;
    line-height: 1.2;
  }

  .summary {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .from {
    color: var(--text-2);
  }

  /* The free tier's day, a sentence or two. */
  .lead {
    color: var(--text-strong);
    font-size: var(--fs-lg);
    font-weight: var(--fw-strong);
  }

  .worth,
  .kinds {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .summary .worth {
    margin-top: var(--space-2);
  }

  .summary p {
    text-wrap: pretty;
  }

  .placeholder {
    width: 60%;
    height: 2.1rem;
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  .history {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .history-head {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    justify-content: space-between;
    min-height: 2rem;
  }

  .history-head h2 {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .entries {
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    list-style: none;
  }

  .entry {
    display: flex;
    gap: var(--space-4);
    align-items: flex-start;
    justify-content: space-between;
    min-height: 4rem;
    padding: var(--space-3) var(--space-4);
  }

  .entry + .entry {
    border-top: 1px solid var(--border);
  }

  .what {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .kind {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .note {
    color: var(--text-2);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  .when {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  /* The amount, and what it paid or came from, by the right edge. */
  .money {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: flex-end;
    max-width: 55%;
    text-align: right;
  }

  .amount {
    color: var(--text-strong);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .paid {
    margin-left: var(--space-2);
    color: var(--text-muted);
  }

  .under {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-wrap: pretty;
  }

  .amount.credit {
    color: var(--ok-text);
  }

  /* The first page's place, quiet, the height of its rows. */
  .skeleton span {
    display: block;
    height: 0.875rem;
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  .skeleton span:first-child {
    width: 30%;
  }

  .skeleton span:last-child {
    width: 18%;
  }

  .failed {
    align-items: center;
  }

  .failed p {
    flex: 1;
  }

  .none {
    color: var(--text-muted);
  }

  .more {
    align-self: center;
  }

</style>
