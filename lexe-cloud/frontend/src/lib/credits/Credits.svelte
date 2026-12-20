<script lang="ts">
import { onMount } from "svelte";
import { errorMessage } from "../api";
import { bearer } from "../session.svelte";
import * as credits from "./api";
import Checkout from "./Checkout.svelte";
import ExpiryNotice from "./ExpiryNotice.svelte";
import { label, when } from "./ledger";
import { DATA_SENT_NOTE, priceList, usd } from "./money";
import Refills from "./Refills.svelte";
import { keepStripeTopup, resumeStripeTopup } from "./stripe";
import TopUp from "./TopUp.svelte";

/**
 * The credits card: the balance, a top-up, refills from a Lexe wallet where
 * this deployment has them, and the latest entries. Calls `onpaid`, if
 * given, once a top-up is paid.
 */
let { onpaid }: { onpaid?: () => void } = $props();

let data = $state<credits.Credits>();
/** The top-up being paid. */
let active = $state<credits.Topup | null>(null);
let notice = $state("");
let error = $state("");

onMount(() => {
  refresh();
  resumeStripe();
});

async function refresh() {
  try {
    data = await credits.getCredits(await bearer());
    error = "";
  } catch (e) {
    error = errorMessage(e);
  }
}

/** Back from Stripe's page, watches the top-up it was for, on its page. */
async function resumeStripe() {
  const id = resumeStripeTopup();
  if (id === null) return;
  try {
    const topup = await credits.getTopup(await bearer(), id);
    if (topup.state === "paid") paid(topup);
    else active = topup;
  } catch (e) {
    error = errorMessage(e);
  }
}

function started(topup: credits.Topup) {
  notice = "";
  if (topup.checkout.kind === "stripe") {
    keepStripeTopup(topup.id);
    location.assign(topup.checkout.url);
    return;
  }
  active = topup;
}

function paid(topup: credits.Topup) {
  active = null;
  notice = `Added ${usd(topup.cents)}.`;
  refresh();
  onpaid?.();
}
</script>

<article class="card wide credits">
  <div class="title-row">
    <h2>Credits</h2>
    {#if data}
      <div class="prices muted small">
        <p>{priceList(data.prices)}</p>
        {#if data.prices.data_gb_cents}
          <p>{DATA_SENT_NOTE}</p>
        {/if}
      </div>
    {/if}
  </div>

  {#if !data}
    <p class="muted" role="status">{error || "Loading…"}</p>
  {:else}
    <p class="figure">{usd(data.balance_cents)}</p>
    {#if data.sleeping_for_balance}
      <p class="notice">Your desktop is asleep until you top up.</p>
    {/if}
    <ExpiryNotice expiry={data.disk_expiry} />
    {#if notice}<p class="added" role="status">{notice}</p>{/if}

    {#if active}
      <Checkout topup={active} onpaid={paid} oncancel={() => (active = null)} />
    {:else if data.providers.length}
      <TopUp
        providers={data.providers}
        toppedUp={data.topped_up}
        onstarted={started}
      />
    {:else}
      <p class="notice">Top-ups are not open yet.</p>
    {/if}

    {#if data.refills}
      <Refills
        refills={data.refills}
        balanceCents={data.balance_cents}
        onchange={refresh}
      />
    {/if}

    <h3>Latest</h3>
    {#if data.entries.length}
      <div class="table-scroll">
        <table>
          <thead>
            <tr>
              <th scope="col">When</th>
              <th scope="col">What</th>
              <th scope="col" class="cents">Amount</th>
            </tr>
          </thead>
          <tbody>
            {#each data.entries as entry (entry.id)}
              <tr>
                <td class="muted">{when(entry)}</td>
                <td>{label(entry)}</td>
                <td class={["cents", entry.cents > 0 && "credit"]}>
                  {entry.cents > 0 ? "+" : ""}{usd(entry.cents)}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else}
      <p class="muted">
        Nothing yet{data.providers.length ? ": top up to get started" : ""}.
      </p>
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  {/if}
</article>

<style>
  .prices {
    text-align: right;
  }

  .prices p {
    margin: 0;
  }

  h3 {
    margin: 1.75rem 0 0.75rem;
    font-size: 1rem;
  }

  .added {
    color: var(--lx-money-go-up);
    font-weight: 600;
  }

  .cents {
    text-align: right;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .credit {
    color: var(--lx-money-go-up);
  }
</style>
