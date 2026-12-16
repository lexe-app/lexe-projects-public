<script lang="ts">
import type { PaymentView, PortalView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import { copyWithToast } from "../ui/clipboard";
import Icon from "../ui/Icon.svelte";
import QrCode from "../ui/QrCode.svelte";
import Spinner from "../ui/Spinner.svelte";
import FakeWallet from "./FakeWallet.svelte";
import {
  chargingLines,
  expiredLine,
  invoiceAmount,
  type PayIntent,
  paidWords,
  pay,
  retry,
  startingLine,
  timeLeft,
  unconfirmedLines,
} from "./payment";

/**
 * A payment in its button's place, as it goes, of which only the server's
 * word marks it paid: on Stripe's page, opening, open, paid, failed or
 * expired; charged to the wallet, or unconfirmed; or an invoice to pay. Or
 * the portal's page, for the card and the renewal.
 */
let {
  payment = null,
  portal = null,
}: { payment?: PaymentView | null; portal?: PortalView | null } = $props();

const status = $derived(payment?.state ?? portal);
const again = $derived<PayIntent | null>(
  payment ? retry(payment) : { kind: "open_portal" },
);
const link = $derived(
  !payment
    ? "Manage on Stripe"
    : payment.price === null
      ? "Add the card on Stripe"
      : "Continue on Stripe",
);
const dismiss = () => dispatch({ kind: "dismiss_payment" });

/** Now, by the second, while an invoice counts down. */
let now = $state(Date.now());
$effect(() => {
  if (status?.kind !== "invoice") return;
  now = Date.now();
  const tick = setInterval(() => (now = Date.now()), 1000);
  return () => clearInterval(tick);
});
</script>

<div class="panel" aria-live="polite">
  {#if status?.kind === "starting"}
    <p class="busy"><Spinner size={14} /> {startingLine(payment)}</p>
  {:else if status?.kind === "ready"}
    {#if payment}
      <!-- Opened in the click's tab already, unless that was blocked. -->
      <a
        class="button wide"
        href={status.url}
        target="_blank"
        rel="noopener noreferrer"
      >
        {link}
      </a>
      <div class="waiting">
        <p class="busy"><Spinner size={14} /> Waiting for Stripe…</p>
        <div class="buttons">
          <button
            type="button"
            class="secondary sm"
            onclick={() => dispatch({ kind: "check_payment" })}
          >
            Check for updates
          </button>
          <button type="button" class="ghost sm" onclick={dismiss}>
            Cancel
          </button>
        </div>
      </div>
    {:else}
      <a class="button" href={status.url} target="_blank" rel="noopener noreferrer">
        {link}
      </a>
      <div class="buttons">
        <button type="button" class="ghost sm" onclick={dismiss}>Close</button>
      </div>
    {/if}
  {:else if status?.kind === "charging" && payment}
    {@const [charging, sats] = chargingLines(payment)}
    <p class="busy"><Spinner size={14} /> {charging}</p>
    {#if sats}<p>{sats}</p>{/if}
    <p class="hint">This updates when the wallet answers.</p>
    <FakeWallet waits="charge" />
  {:else if status?.kind === "unconfirmed"}
    {#each unconfirmedLines(status.cant_check) as line (line)}<p>{line}</p>{/each}
    <div class="buttons">
      <button
        type="button"
        class="secondary sm"
        onclick={() => dispatch({ kind: "check_payment" })}
      >
        Check again
      </button>
      <button type="button" class="ghost sm" onclick={dismiss}>Close</button>
    </div>
  {:else if status?.kind === "invoice" && payment}
    <div class="invoice">
      <QrCode text={status.invoice} label="The Lightning invoice" />
      <p>{invoiceAmount(payment, status.sats)}</p>
      <p>Pay this from any Lightning wallet.</p>
      <p class="hint">Expires in {timeLeft(status.expires_at, now)}</p>
      <div class="buttons">
        <button
          type="button"
          class="secondary sm"
          onclick={() => copyWithToast(status.invoice, "Invoice copied")}
        >
          Copy invoice
        </button>
        <a class="button sm" href="lightning:{status.invoice}">
          Open in wallet
        </a>
        <button type="button" class="ghost sm" onclick={dismiss}>Close</button>
      </div>
      <FakeWallet waits="invoice" />
    </div>
  {:else if status?.kind === "paid" && payment}
    <p>{paidWords(payment)}</p>
    <div class="buttons">
      <button type="button" class="secondary sm" onclick={dismiss}>Done</button>
    </div>
  {:else if status}
    {#if status.kind === "failed"}
      <div class="callout bad" role="alert">
        <Icon name="alert" size={16} />
        <p>{status.error.message}</p>
      </div>
    {:else if payment}
      <p>{expiredLine(payment)}</p>
    {/if}
    <div class="buttons">
      {#if again}
        <button type="button" class="secondary sm" onclick={() => pay(again)}>
          {status.kind === "expired" && payment?.method === "invoice"
            ? "New invoice"
            : "Try again"}
        </button>
      {/if}
      <button type="button" class="ghost sm" onclick={dismiss}>Close</button>
    </div>
  {/if}
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    align-items: flex-start;
    margin-top: var(--space-1);
  }

  .busy {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-2);
  }

  .wide {
    width: 100%;
  }

  .invoice {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    align-items: center;
    width: 100%;
    text-align: center;
  }

  .waiting {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    width: 100%;
    margin-top: var(--space-1);
  }

  /* The words on the left, and what may be done on the right. */
  .waiting p {
    margin-right: auto;
    font-size: var(--fs-sm);
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .invoice .buttons {
    justify-content: center;
  }
</style>
