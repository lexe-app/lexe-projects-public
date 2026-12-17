<script lang="ts">
import { tick } from "svelte";
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { dollarWords, topUpCreditWords } from "../lib/client";
import { keepFocus } from "../ui/refocus.svelte";
import Chooser from "./Chooser.svelte";
import { type Choice, extraLabel, payWith } from "./methods";
import {
  close,
  isOpen,
  paymentIn,
  places,
  startPayment,
} from "./places.svelte";
import {
  allowed,
  centsOf,
  extraAbout,
  extraActive,
  lacking,
  showsExtra,
  startingDollars,
} from "./topUp";

/**
 * The Plan panel's extra credits, bought once, used once the week's
 * subscription credits run out, never expiring. While the plan is active,
 * a form in place buys more, paid by a method, a new card, or an invoice;
 * else only those left show, if any are.
 */
let { credits }: { credits: CreditsView } = $props();

const id = $props.id();
const offer = $derived(credits.offer);
const active = $derived(extraActive(credits));
const open = $derived(active && isOpen("extra", credits));
const payment = $derived(paymentIn("extra", credits));
/** The amount holds while its payment is under way. */
const paying = $derived(!!payment && payment.state.kind !== "failed");
const cents = $derived(places.dollars === null ? null : centsOf(places.dollars));
const ok = $derived(allowed(cents, offer));
const price = $derived(ok && cents !== null ? dollarWords(cents) : null);
let section = $state<HTMLElement>();
let buyButton = $state<HTMLButtonElement>();
let amount = $state<HTMLInputElement>();

// Open for a payment this page didn't start, as after a reload, the amount
// is the payment's.
$effect(() => {
  if (!open || places.dollars !== null) return;
  places.dollars =
    payment?.price?.replace(/[$,]/g, "") ?? startingDollars(offer);
});

// Focus that went with the form goes to the button that opens it.
keepFocus(
  (focused) => !!section?.contains(focused),
  () => [open, credits],
  () => (open ? null : buyButton),
);

async function openForm() {
  places.dollars = startingDollars(offer);
  places.open.add("extra");
  await tick();
  amount?.focus();
  amount?.select();
}

function act(choice: Choice) {
  if (cents === null || !ok) return;
  const by = payWith(choice);
  startPayment("extra", { kind: "buy_credits", cents, by }, credits);
}
</script>

<!-- None left, and none to buy without the plan: nothing at all. -->
{#if showsExtra(credits)}
  <section class="extra" aria-labelledby="{id}-title" bind:this={section}>
    <div class="head">
      <div class="text">
        <h3 class="name" id="{id}-title">Extra credits</h3>
        <p class={["value", lacking(credits) && "negative"]}>
          {credits.balance}
        </p>
      </div>
      {#if active && !open}
        <button
          type="button"
          class="secondary sm"
          aria-describedby="{id}-title"
          bind:this={buyButton}
          onclick={openForm}
        >
          Buy extra credits
        </button>
      {/if}
    </div>
    <p class="about">{extraAbout(credits)}</p>

    {#if open && places.dollars !== null}
      <form class="buy" onsubmit={(e) => e.preventDefault()} novalidate>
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
              readonly={paying}
              bind:this={amount}
              bind:value={places.dollars}
            />
          </div>
          <p class="hint" id="{id}-range">
            From {offer.top_up_min} to {offer.top_up_max}
          </p>
        </div>
        <p class="buys" id="{id}-buys" aria-live="polite">
          {ok && cents !== null ? topUpCreditWords(cents) : ""}
        </p>
        <Chooser
          {credits}
          place="extra"
          legend="Pay with"
          legendAs="label"
          invoice
          picked={credits.methods.top_up ?? credits.methods.plan}
          disabled={!ok}
          label={(choice) => extraLabel(choice, price)}
          {act}
          oncancel={() => close("extra", credits)}
        />
      </form>
    {/if}
  </section>
{/if}

<style>
  /* A group of the Plan panel, under its rule, as its settings are. */
  .extra {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin-top: var(--space-3);
    padding-top: var(--space-5);
    border-top: 1px solid var(--border);
  }

  .head {
    display: flex;
    gap: var(--space-4);
    align-items: center;
    justify-content: space-between;
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .name {
    margin: 0;
    color: var(--text-strong);
    font-size: var(--fs-base);
    font-weight: var(--fw-label);
  }

  .value {
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }

  .value.negative {
    color: var(--bad);
  }

  .about {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-wrap: pretty;
  }

  .buy {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin-top: var(--space-4);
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
    margin-bottom: var(--space-2);
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }
</style>
