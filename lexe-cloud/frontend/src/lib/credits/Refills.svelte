<script lang="ts">
import { errorMessage } from "../api";
import { date } from "../format";
import { bearer } from "../session.svelte";
import * as credits from "./api";
import ConnectWallet from "./ConnectWallet.svelte";
import { parseUsd, usd } from "./money";
import { lastRefillText, refilling, refillRule, sentence } from "./refills";

/**
 * The credits card's refills: connecting a Lexe wallet, or the one
 * connected, with its target, its switch and its last refill. Calls
 * `onchange` to have the card reload, as after a change or while a refill
 * is due.
 */
let {
  refills,
  balanceCents,
  onchange,
}: {
  refills: credits.Refills;
  balanceCents: number;
  onchange: () => void;
} = $props();

/** How often the card reloads while a refill is due or being paid. */
const POLL_MS = 3000;
/** How long it reloads for, since a refill takes seconds when it works. */
const FOLLOW_MS = 2 * 60_000;

const wallet = $derived(refills.wallet);
/** Connecting the wallet again, to replace the one connected. */
let reconnecting = $state(false);
/** The target field, as typed; the wallet's until edited. */
let target = $state<string>();
let busy = $state(false);
let error = $state("");
/** When the card began following a refill, if it is. */
let followingSince = 0;

const targetText = $derived(target ?? String((wallet?.target_cents ?? 0) / 100));
const targetCents = $derived(parseUsd(targetText));
const targetOk = $derived(
  targetCents !== undefined &&
    targetCents >= credits.MIN_TARGET_CENTS &&
    targetCents <= credits.MAX_TARGET_CENTS,
);

// While a refill is due or being paid, reload until it settles, for a
// while: one the wallet couldn't pay lapses only after 20 minutes.
$effect(() => {
  if (!wallet || !refilling(wallet, balanceCents)) {
    followingSince = 0;
    return;
  }
  followingSince ||= Date.now();
  if (Date.now() - followingSince > FOLLOW_MS) return;
  const timer = setTimeout(onchange, POLL_MS);
  return () => clearTimeout(timer);
});

/** Runs `change`, then reloads the card. */
async function run(change: (token: string) => Promise<unknown>) {
  busy = true;
  error = "";
  try {
    await change(await bearer());
    target = undefined;
    followingSince = 0;
    onchange();
  } catch (e) {
    error = errorMessage(e);
  } finally {
    busy = false;
  }
}

function saveTarget(e: SubmitEvent) {
  e.preventDefault();
  if (!targetOk) return;
  run((token) => credits.changeWallet(token, { target_cents: targetCents }));
}

function connected() {
  reconnecting = false;
  followingSince = 0;
  onchange();
}
</script>

<section class="refills" aria-labelledby="refills-title">
  <h3 id="refills-title">Refills</h3>

  {#if !wallet || reconnecting}
    {#if !wallet}
      <p class="muted">
        Connect your Lexe wallet, and it tops up your credit when it runs low.
      </p>
    {/if}
    <ConnectWallet
      fake={refills.fake}
      targetCents={wallet?.target_cents}
      onconnected={connected}
      oncancel={wallet ? () => (reconnecting = false) : undefined}
    />
  {:else}
    {#if wallet.failure}
      <div class="notice" role="alert">
        <p>Refills are off. {sentence(wallet.failure)}</p>
        <p>Switch them back on once that's fixed, or connect your wallet again.</p>
      </div>
    {:else if wallet.refills_on}
      <p>{refillRule(wallet.target_cents)}</p>
    {:else}
      <p>Refills are off.</p>
    {/if}
    {#if wallet.last_refill}
      <p class="muted small" role="status">{lastRefillText(wallet.last_refill)}</p>
    {/if}

    <label class="switch">
      <input
        type="checkbox"
        checked={wallet.refills_on}
        disabled={busy}
        onchange={(e) => {
          // The box shows what the server says, which the reload brings.
          // Left as clicked, it would stay on after the wallet refused at
          // once, as the reload's `refills_on` would not have changed.
          const on = e.currentTarget.checked;
          e.currentTarget.checked = wallet.refills_on;
          run((token) => credits.changeWallet(token, { refills_on: on }));
        }}
      />
      Refill from my Lexe wallet
    </label>

    <form class="target" onsubmit={saveTarget}>
      <label>
        Target, in dollars
        <span class="row">
          <input
            type="text"
            inputmode="decimal"
            value={targetText}
            oninput={(e) => (target = e.currentTarget.value)}
            aria-invalid={!targetOk}
          />
          <button
            type="submit"
            class="secondary"
            disabled={busy ||
              !targetOk ||
              targetCents === wallet.target_cents}>Set target</button
          >
        </span>
      </label>
      {#if !targetOk}
        <p class="hint small error">
          From {usd(credits.MIN_TARGET_CENTS)} to {usd(credits.MAX_TARGET_CENTS)}.
        </p>
      {/if}
    </form>

    <div class="actions">
      <button
        type="button"
        class="secondary"
        disabled={busy}
        onclick={() => (reconnecting = true)}>Connect again</button
      >
      <button
        type="button"
        class="secondary"
        disabled={busy}
        onclick={() => run(credits.disconnectWallet)}>Disconnect</button
      >
    </div>
    <p class="muted small">
      Connected {date(wallet.connected_at)}. Disconnecting stops refills, and
      your credit stays.
    </p>
  {/if}

  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>

<style>
  h3 {
    margin: 1.75rem 0 0.75rem;
    font-size: 1rem;
  }

  .refills p {
    margin: 0.5rem 0 0;
  }

  .notice p:first-child {
    margin: 0;
  }

  .switch {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin-top: 1rem;
  }

  .row {
    display: flex;
    gap: 0.5rem;
  }

  .row input {
    width: 8rem;
  }
</style>
