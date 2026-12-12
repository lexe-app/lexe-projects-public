<script lang="ts">
import { ApiError, ErrorCode, errorMessage } from "../api";
import { bearer } from "../session.svelte";
import * as credits from "./api";
import { sats, usd } from "./money";
import QrCode from "./QrCode.svelte";

/**
 * Pays `topup` the way its provider takes it: fake money's button, an
 * invoice to pay from any wallet, an invoice an NWC wallet pays, or, back
 * from Stripe's page, Stripe's confirmation. Polls it until it's paid, then
 * calls `onpaid`.
 */
let {
  topup: started,
  onpaid,
  oncancel,
}: {
  topup: credits.Topup;
  onpaid: (topup: credits.Topup) => void;
  oncancel: () => void;
} = $props();

/** How often it asks the server, which asks the provider. */
const POLL_MS = 2000;

let topup = $derived(started);
let now = $state(Date.now() / 1000);
let error = $state("");
let paying = $state(false);
let copied = $state(false);
let nwcUri = $state("");

const id = $derived(topup.id);
const kind = $derived(topup.checkout.kind);
const pending = $derived(topup.state === "pending");
const left = $derived(Math.max(0, Math.round(topup.expires_at - now)));

// Ask until it's paid or expired; fake money waits for its button.
$effect(() => {
  if (kind === "fake") return;
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const poll = async () => {
    try {
      settled(await credits.getTopup(await bearer(), id));
    } catch {
      // Ride out a failed check: the next may work.
    }
    if (!stopped && topup.state === "pending") {
      timer = setTimeout(poll, POLL_MS);
    }
  };
  timer = setTimeout(poll, POLL_MS);
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
});

// Count down while it waits.
$effect(() => {
  if (!pending) return;
  const timer = setInterval(() => (now = Date.now() / 1000), 1000);
  return () => clearInterval(timer);
});

function settled(next: credits.Topup) {
  topup = next;
  if (next.state === "paid") onpaid(next);
}

/** Runs `pay`, showing what went wrong if it fails. */
async function attempt(pay: (token: string) => Promise<credits.Topup>) {
  paying = true;
  error = "";
  try {
    settled(await pay(await bearer()));
  } catch (e) {
    error =
      e instanceof ApiError && e.code === ErrorCode.TopupNotPending
        ? "This top-up is no longer waiting for payment."
        : errorMessage(e);
  } finally {
    paying = false;
  }
}

async function copy(invoice: string) {
  await navigator.clipboard.writeText(invoice);
  copied = true;
}

/** `m:ss`. */
function clock(secs: number): string {
  return `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
}
</script>

<section class="checkout" aria-label="Payment">
  <p class="amount">
    <strong>{usd(topup.cents)}</strong>
    {#if topup.checkout.kind === "lightning"}
      <span class="muted">{sats(topup.checkout.sats)}</span>
    {/if}
  </p>

  {#if topup.state === "expired"}
    <p>This top-up expired before it was paid.</p>
    <div class="actions">
      <button type="button" onclick={oncancel}>Start over</button>
    </div>
  {:else if topup.state === "paid"}
    <p role="status">Paid.</p>
  {:else if topup.checkout.kind === "fake"}
    <p>This is fake money: nothing is paid.</p>
    <div class="actions">
      <button
        type="button"
        disabled={paying}
        onclick={() => attempt((token) => credits.fakePay(token, id))}
        >Pay {usd(topup.cents)}</button
      >
      <button type="button" class="secondary" onclick={oncancel}>Cancel</button>
    </div>
  {:else if topup.checkout.kind === "stripe"}
    <p role="status">Waiting for Stripe to confirm your payment…</p>
    <div class="actions">
      <button type="button" class="secondary" onclick={oncancel}>Close</button>
    </div>
  {:else if topup.provider === "nwc"}
    {@const invoice = topup.checkout.invoice}
    <p>
      Paste a connection from your wallet that may pay invoices. It pays this
      invoice and is not kept.
    </p>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        attempt((token) => credits.payWithNwc(token, id, nwcUri.trim()));
      }}
    >
      <label>
        Wallet connection
        <textarea
          rows="3"
          placeholder="nostr+walletconnect://…"
          spellcheck="false"
          autocomplete="off"
          bind:value={nwcUri}
        ></textarea>
      </label>
      <div class="actions">
        <button type="submit" disabled={!nwcUri.trim() || paying}>
          {paying ? "Paying…" : `Pay ${sats(topup.checkout.sats)}`}
        </button>
        <button type="button" class="secondary" onclick={() => copy(invoice)}
          >{copied ? "Copied" : "Copy invoice instead"}</button
        >
        <button type="button" class="secondary" onclick={oncancel}
          >Cancel</button
        >
      </div>
    </form>
    <p class="muted small" role="status">Expires in {clock(left)}</p>
  {:else}
    {@const invoice = topup.checkout.invoice}
    <QrCode text={`lightning:${invoice}`.toUpperCase()} />
    <div class="actions">
      <a class="button" href="lightning:{invoice}">Open in wallet</a>
      <button type="button" class="secondary" onclick={() => copy(invoice)}
        >{copied ? "Copied" : "Copy invoice"}</button
      >
      <button type="button" class="secondary" onclick={oncancel}>Cancel</button>
    </div>
    <p class="muted small" role="status">
      Waiting for payment, from the Lexe app or any Lightning wallet. Expires in
      {clock(left)}
    </p>
  {/if}

  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>

<style>
  .checkout {
    margin-top: 1rem;
  }

  .amount {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    margin: 0 0 0.75rem;
  }

  .amount strong {
    font-size: 1.25rem;
  }

  textarea {
    font-family: var(--font-mono);
    font-size: 0.875rem;
  }
</style>
