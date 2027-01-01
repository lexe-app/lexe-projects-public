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
import { allowed, centsOf, extraActive, startingDollars } from "./topUp";

let { credits, offered }: { credits: CreditsView; offered: boolean } = $props();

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

export async function openForm() {
  if (!offered) return;
  places.dollars ??= startingDollars(offer);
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

{#if offered || open}
  <div class="extra" bind:this={section}>
    {#if offered && !open}
      <button
        type="button"
        class="secondary open"
        bind:this={buyButton}
        onclick={openForm}
      >
        Buy extra credits
      </button>
    {/if}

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
  </div>
{/if}

<style>
  /* Small, as it supports the amount above it. */
  .open {
    height: 2.25rem;
    min-height: 2.25rem;
    font-size: var(--fs-sm);
  }

  .buy {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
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
