<script lang="ts">
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { dollarWords, topUpCreditWords } from "../lib/client";
import PaymentPanel from "./PaymentPanel.svelte";
import { pay, paymentFor } from "./payment";
import {
  allowed,
  centsOf,
  payLabel,
  planFirst,
  startingDollars,
} from "./topUp";

/**
 * The credits that top-ups added: never expiring, spent after the week's
 * allowance, and added only while the plan is active, in a small form.
 */
let { credits }: { credits: CreditsView } = $props();

const id = $props.id();
/** The amount typed, in dollars, while the form shows. */
let dollars = $state<string | null>(null);
const cents = $derived(dollars === null ? null : centsOf(dollars));
const ok = $derived(allowed(cents, credits.offer));
const payment = $derived(paymentFor(credits, "top_up"));
/** What the amount costs, once allowed. */
const price = $derived(ok && cents !== null ? dollarWords(cents) : null);
/** The ways a top-up may be paid now, each with its button. */
const methods = $derived(
  credits.can.top_up_by.flatMap((method) => {
    const label = payLabel(method, price);
    return label ? [{ method, label }] : [];
  }),
);
/** Out of credit for want of credits, as no plan or a lapsed one isn't. */
const lacking = $derived(credits.out_of_credit && credits.balance_micro <= 0);
const needed = $derived(planFirst(credits));

/**
 * Brings the plan's card to the top of the page, lit for a moment, as a page
 * that shows both cards already may have nowhere to scroll.
 */
function showPlan() {
  const heading = document.getElementById("plan-title");
  const card = heading?.closest("section");
  card?.scrollIntoView();
  card?.animate([{ background: "var(--accent-soft)", offset: 0 }], 2000);
  heading?.focus({ preventScroll: true });
}

/** Pays for the amount the way its button says, or Enter the first way. */
function submit(e: SubmitEvent) {
  e.preventDefault();
  if (cents === null || !ok) return;
  const pressed = (e.submitter as HTMLButtonElement | null)?.value;
  const way = methods.find((m) => m.method === pressed) ?? methods[0];
  if (!way) return;
  pay({ kind: "top_up", cents, method: way.method });
  dollars = null;
}
</script>

<section class="card" aria-labelledby="{id}-title">
  <h2 id="{id}-title" class="label">Added credits</h2>
  <p class={["added", lacking && "negative"]}>{credits.balance}</p>
  {#if payment}
    <PaymentPanel {payment} />
  {:else if !methods.length}
    <p class="hint">
      Credits are used to pay for chatting and your cloud computer.
      {#if needed}
        <button type="button" class="link" onclick={showPlan}>
          {needed.link}
        </button>
        {needed.rest}
      {/if}
    </p>
  {:else if dollars === null}
    <div>
      <button
        type="button"
        class="secondary"
        onclick={() => (dollars = startingDollars(credits.offer))}
      >
        Add credits
      </button>
    </div>
  {:else}
    <form class="top-up" onsubmit={submit} novalidate>
      <div class="field">
        <label for="{id}-dollars">Amount</label>
        <div class="dollars">
          <span aria-hidden="true">$</span>
          <input
            id="{id}-dollars"
            inputmode="decimal"
            autocomplete="off"
            aria-invalid={!ok}
            aria-describedby="{id}-range {id}-buys"
            bind:value={dollars}
          />
        </div>
        <p class="hint" id="{id}-range">
          From {credits.offer.top_up_min} to {credits.offer.top_up_max}
        </p>
      </div>
      <p class="buys" id="{id}-buys" aria-live="polite">
        {ok && cents !== null ? topUpCreditWords(cents) : ""}
      </p>
      <div class="buttons">
        {#each methods as { method, label }, i (method)}
          <button
            type="submit"
            class={i > 0 ? "secondary" : undefined}
            value={method}
            disabled={!ok}
          >
            {label}
          </button>
        {/each}
        <button type="button" class="ghost" onclick={() => (dollars = null)}>
          Cancel
        </button>
      </div>
    </form>
  {/if}
</section>

<style>
  .added {
    color: var(--text-strong);
    font-variant-numeric: tabular-nums;
  }

  .negative {
    color: var(--bad);
  }

  .hint .link {
    font-size: inherit;
  }

  .top-up {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-top: var(--space-2);
  }

  .dollars {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    max-width: 12rem;
    color: var(--text-muted);
  }

  .buys {
    min-height: 1.5em;
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
