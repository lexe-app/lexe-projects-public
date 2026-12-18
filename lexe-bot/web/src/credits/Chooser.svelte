<script lang="ts">
import { onMount, tick } from "svelte";
import type { CreditsView, PayWith } from "../../wasm/lexe_bot_wasm.js";
import Icon from "../ui/Icon.svelte";
import { keepFocus } from "../ui/refocus.svelte";
import Spinner from "../ui/Spinner.svelte";
import {
  type Choice,
  choiceOf,
  chooserRows,
  firstRow,
  paymentKey,
} from "./methods";
import PaymentPanel from "./PaymentPanel.svelte";
import { failureWords } from "./payment";
import {
  connectWallet,
  dismissFlow,
  dismissPayment,
  flowIn,
  type Place,
  payAgain,
  paymentIn,
  places,
} from "./places.svelte";
import WalletConnect from "./WalletConnect.svelte";
import { connectHint } from "./wallet";

/**
 * Picks how to pay, as a radio list: the methods added, then what isn't
 * added yet, a card or a wallet, and with `invoice` a one-off invoice. The
 * caller's main button acts on the pick, and a payment it starts shows in
 * the buttons' place, or, once failed, says why over them; "Cancel" closes
 * it. A wallet connects across the list, under its row, and is then
 * picked. What it starts shows in `place`.
 */
let {
  credits,
  place,
  legend,
  legendAs = "heading",
  only = "all",
  invoice = false,
  picked,
  hint = null,
  label,
  busy = null,
  disabled = false,
  focus = false,
  act,
  oncancel,
}: {
  credits: CreditsView;
  place: Place;
  legend: string;
  /** How the legend shows: as a question, a form field's label, or not. */
  legendAs?: "heading" | "label" | "hidden";
  /** The rows: every one, or only what may be added. */
  only?: "all" | "new";
  /** Offers to pay one invoice, last. */
  invoice?: boolean;
  /** The method picked for this purpose before, which starts picked. */
  picked: PayWith | null;
  /** A line above the buttons. */
  hint?: string | null;
  /** The main button's words for `choice`. */
  label: (choice: Choice) => string;
  /** What shows in the buttons' place while the core changes what they asked. */
  busy?: string | null;
  /** Whether the main button is off, as for an amount not allowed. */
  disabled?: boolean;
  /** Whether the list takes focus as it opens. */
  focus?: boolean;
  /** Acts on `choice`. */
  act: (choice: Choice) => void;
  oncancel: () => void;
} = $props();

const id = $props.id();
const rows = $derived(chooserRows(credits, { only, invoice }));
const payment = $derived(paymentIn(place, credits));
const failed = $derived(payment?.state.kind === "failed" ? payment : null);
const flow = $derived(flowIn(place, credits));

/** The row picked: the flow's, the user's, the payment's, or the first. */
const selected = $derived.by(() => {
  if (flow) return "connect";
  const open = (key: string | null | undefined) =>
    rows.some((row) => row.key === key && !row.off);
  const pick = places.picks.get(place);
  if (open(pick)) return pick;
  const paying = payment && paymentKey(credits, payment);
  if (open(paying)) return paying;
  return firstRow(rows, picked);
});
const choice = $derived(selected ? choiceOf(credits, selected) : null);
/** The pick holds while anything runs. */
const locked = $derived(!!busy || !!flow || (!!payment && !failed));

let fieldset = $state<HTMLElement>();
let list = $state<HTMLElement>();
let flowEl = $state<HTMLElement>();
let paymentEl = $state<HTMLElement>();
let busyEl = $state<HTMLElement>();

onMount(() => {
  if (focus) focusPicked();
});

// Focus that goes with what changed goes to what takes its place: a
// payment's or a flow's first control, else their words, or the line that
// waits, else the row picked.
keepFocus(
  (focused) => !!fieldset?.contains(focused),
  () => [payment?.state.kind, flow?.kind, busy, selected],
  () => {
    const shown = paymentEl ?? (flow ? flowEl : null) ?? busyEl;
    return shown
      ? (shown.querySelector<HTMLElement>("a[href], button") ?? shown)
      : checked();
  },
);

function checked(): HTMLElement | null {
  return list?.querySelector<HTMLInputElement>("input:checked") ?? null;
}

async function focusPicked() {
  await tick();
  checked()?.focus();
}

function go() {
  if (!choice || !selected || locked || disabled) return;
  places.picks.set(place, selected);
  act(choice);
}
</script>

<fieldset class="chooser" bind:this={fieldset}>
  <legend class={legendAs === "hidden" ? "sr-only" : `as-${legendAs}`}>
    {legend}
  </legend>
  <div class="rows" bind:this={list}>
    {#each rows as row (row.key)}
      <label class={["row", row.off && "off"]}>
        <input
          type="radio"
          name={id}
          value={row.key}
          checked={selected === row.key}
          disabled={row.off || (locked && selected !== row.key)}
          onchange={() => places.picks.set(place, row.key)}
        />
        <Icon name={row.icon} size={20} />
        <span class="text">
          <span class="name">{row.name}</span>
          <span class={["line", row.off && "why"]}>{row.line}</span>
        </span>
      </label>
      {#if row.key === "connect" && selected === "connect"}
        <div class="connect" tabindex="-1" bind:this={flowEl}>
          <WalletConnect
            panel={flow}
            hint={connectHint(credits)}
            onconnect={(how) => connectWallet(place, how)}
            onpaste={(uri, wallet) =>
              connectWallet(place, { kind: "pasted", uri, wallet })}
            ondismiss={dismissFlow}
          >
            {#snippet lead()}
              <p class="lead">
                Connect a Lightning wallet to let lexe.bot charge the wallet.
              </p>
            {/snippet}
          </WalletConnect>
        </div>
      {/if}
    {/each}
  </div>
  {#if hint}<p class="hint">{hint}</p>{/if}
  {#if failed}
    {@const { heading, lines } = failureWords(failed)}
    <div class="callout bad" role="alert">
      <Icon name="alert" size={16} />
      <div class="callout-text">
        <p class="title">{heading}</p>
        {#each lines as line (line)}<p>{line}</p>{/each}
      </div>
    </div>
  {/if}
  {#if payment && !failed}
    <div class="payment" tabindex="-1" bind:this={paymentEl}>
      <PaymentPanel
        {payment}
        ondismiss={dismissPayment}
        onagain={places.payment?.place === place
          ? () => payAgain(place, credits)
          : undefined}
      />
    </div>
  {:else if busy}
    <p class="busy" aria-live="polite" tabindex="-1" bind:this={busyEl}>
      <Spinner size={14} />
      {busy}
    </p>
  {:else if !flow}
    <div class="buttons">
      {#if choice}
        <!-- A submit button, so that Enter in a form around it acts. -->
        <button type="submit" {disabled} onclick={go}>{label(choice)}</button>
      {/if}
      <button type="button" class="ghost" onclick={oncancel}>Cancel</button>
    </div>
  {/if}
</fieldset>

<style>
  .chooser {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-bottom: var(--space-3);
    padding: 0;
    color: var(--text-strong);
    font-weight: var(--fw-strong);
  }

  /* As a form field's label, by its own field. */
  legend.as-label {
    margin-bottom: var(--space-2);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  .rows {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }

  .row {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    padding: var(--space-3) var(--space-4);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease);
  }

  .rows > * + * {
    border-top: 1px solid var(--border);
  }

  .row:hover,
  .row:has(input:checked) {
    background: var(--surface-2);
  }

  .row.off,
  .row:has(input:disabled:not(:checked)) {
    cursor: not-allowed;
  }

  .row.off:hover,
  .row:has(input:disabled:not(:checked)):hover {
    background: none;
  }

  .row > :global(svg) {
    color: var(--text-muted);
  }

  .row:has(input:checked) > :global(svg) {
    color: var(--text-strong);
  }

  .row input {
    flex: none;
    width: 1rem;
    height: 1rem;
    min-height: 0;
    margin: 0;
    padding: 0;
    accent-color: var(--text-strong);
    cursor: inherit;
  }

  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .name {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .off .name {
    color: var(--text-muted);
  }

  .line {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .line.why {
    color: var(--warn-text);
  }

  /* Its row's, across the list: the wallets, then a flow centred as the
   * wallet card's is. */
  .rows > .connect {
    padding: var(--space-2) var(--space-4) var(--space-5);
    border-top: 0;
    background: var(--surface-2);
  }

  /* Over the wallets, centred as they are. */
  .lead {
    color: var(--text-2);
    font-size: var(--fs-sm);
    text-align: center;
    text-wrap: balance;
  }

  .connect :global(button.secondary:hover) {
    background: var(--surface);
  }

  /* Focused only to keep focus as what held it goes. */
  .rows > .connect,
  .payment,
  .busy {
    outline: none;
  }

  .callout-text {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .callout .title {
    font-weight: var(--fw-strong);
  }

  .busy {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
    min-height: 2.5rem;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .hint {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-wrap: pretty;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  /* Alone, its words by the edge, as the rows' are. */
  .buttons > .ghost:first-child {
    margin-left: calc(-1 * var(--space-4));
  }
</style>
