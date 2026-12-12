<script lang="ts">
import { ApiError, ErrorCode, errorMessage } from "../api";
import { bearer } from "../session.svelte";
import * as credits from "./api";
import { PROVIDER_NAMES } from "./ledger";
import { parseUsd, usd } from "./money";

/**
 * Picks an amount and a way to pay, then starts the top-up: `onstarted`
 * gets it to pay. The ways this deployment lacks show, disabled. An account
 * that has never topped up is offered $1 to try it.
 */
let {
  providers,
  toppedUp,
  onstarted,
}: {
  providers: credits.TopupProvider[];
  toppedUp: boolean;
  onstarted: (topup: credits.Topup) => void;
} = $props();

/** The amounts offered, in cents. */
const AMOUNTS = [100, 500, 1000, 2000, 5000];

type Option = { provider: credits.TopupProvider; detail: string };

/** How each way to pay reads, in the order offered. */
const OPTIONS: Option[] = [
  { provider: "stripe", detail: "Visa, Mastercard and more, on Stripe" },
  { provider: "lexe", detail: "An invoice, from the Lexe app or any wallet" },
  { provider: "nwc", detail: "Your wallet pays, over Nostr Wallet Connect" },
];
const FAKE: Option = { provider: "fake", detail: "Fake money: nothing is paid" };

/** Fake money first, where there is any: dev and staging. */
const options = $derived(
  providers.includes("fake") ? [FAKE, ...OPTIONS] : OPTIONS,
);

/** The amount picked; until then, $1 for a first top-up, else $5. */
let picked = $state<number>();
const amount = $derived(picked ?? (toppedUp ? 500 : 100));
/** The other amount field, as typed. */
let other = $state("");
let provider = $state<credits.TopupProvider>();
let starting = $state(false);
let error = $state("");

const cents = $derived(other.trim() ? parseUsd(other) : amount);
const inRange = $derived(
  cents !== undefined &&
    cents >= credits.MIN_TOPUP_CENTS &&
    cents <= credits.MAX_TOPUP_CENTS,
);
/** The first way to pay this deployment has, until one is picked. */
const chosen = $derived(
  provider ?? options.find((o) => providers.includes(o.provider))?.provider,
);

async function start(e: SubmitEvent) {
  e.preventDefault();
  const way = chosen;
  if (!way || !inRange || cents === undefined) return;
  starting = true;
  error = "";
  try {
    onstarted(await credits.startTopup(await bearer(), way, cents));
  } catch (e) {
    const limited = e instanceof ApiError && e.code === ErrorCode.RateLimited;
    error = limited && way === "stripe" ? cardLimited() : errorMessage(e);
  } finally {
    starting = false;
  }
}

/** Past the backend's 5 card top-ups an hour, `card_topup_account`. */
function cardLimited(): string {
  const limit = "You can start 5 card payments an hour. Try again later";
  return providers.includes("lexe")
    ? `${limit}, or pay with Lightning.`
    : `${limit}.`;
}
</script>

<form class="top-up" onsubmit={start}>
  <fieldset>
    <legend>Amount</legend>
    <div class="amounts">
      {#each AMOUNTS as option (option)}
        <button
          type="button"
          class={["secondary", !other.trim() && amount === option && "picked"]}
          aria-pressed={!other.trim() && amount === option}
          onclick={() => {
            picked = option;
            other = "";
          }}>{usd(option)}</button
        >
      {/each}
      <label class="other">
        <span class="sr-only">Other amount, in dollars</span>
        <input
          type="text"
          inputmode="decimal"
          placeholder="Other"
          bind:value={other}
          aria-invalid={other.trim() !== "" && !inRange}
        />
      </label>
    </div>
    {#if other.trim() && !inRange}
      <p class="small error">
        From {usd(credits.MIN_TOPUP_CENTS)} to {usd(credits.MAX_TOPUP_CENTS)}.
      </p>
    {/if}
  </fieldset>

  <fieldset>
    <legend>Pay with</legend>
    {#each options as option (option.provider)}
      {@const available = providers.includes(option.provider)}
      <label class={["way", !available && "unavailable"]}>
        <input
          type="radio"
          name="provider"
          value={option.provider}
          checked={chosen === option.provider}
          disabled={!available}
          onchange={() => (provider = option.provider)}
        />
        <span>
          <strong>{PROVIDER_NAMES[option.provider]}</strong>
          <span class="muted small">
            {available ? option.detail : "Not set up here yet"}
          </span>
        </span>
      </label>
    {/each}
  </fieldset>

  <div class="actions">
    <button type="submit" disabled={!chosen || !inRange || starting}>
      {starting ? "Starting…" : `Top up ${inRange && cents ? usd(cents) : ""}`}
    </button>
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</form>

<style>
  fieldset {
    margin: 1rem 0 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-bottom: 0.5rem;
    font-weight: 500;
  }

  .amounts {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .amounts .picked {
    border-color: var(--lx-foreground);
    background: var(--lx-clear-b-50);
  }

  /* Not the form-wide label layout. */
  .top-up label.other {
    margin: 0;
  }

  .other input {
    width: 7rem;
    height: 100%;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--lx-clear-b-300);
    border-radius: 999px;
    background: var(--surface);
    font: inherit;
  }

  .top-up label.way {
    flex-direction: row;
    align-items: flex-start;
    gap: 0.75rem;
    margin-top: 0.5rem;
    font-weight: 400;
    cursor: pointer;
  }

  .way > span {
    display: flex;
    flex-direction: column;
  }

  .way input {
    margin-top: 0.3rem;
  }

  .top-up label.way.unavailable {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
</style>
