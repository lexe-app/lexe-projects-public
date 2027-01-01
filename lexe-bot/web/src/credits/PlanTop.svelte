<script lang="ts">
/**
 * The plan at the top of Credits: its status in a word, its price, where it
 * stands and the one thing to do about it.
 */
import type { CreditsSummary } from "../../wasm/lexe_bot_wasm.js";
import { plural } from "../lib/format";
import { openSettings, settingsDestination } from "../settings/open";
import { ADD_EMAIL } from "../settings/sections";
import { date, dateTime, planStatus, summaryPlanPrice } from "./plan";

let {
  summary,
  openPlan,
}: {
  summary: CreditsSummary;
  /** Opens the plan's details, at the choice of how to pay with `choose`. */
  openPlan: (choose: boolean) => void;
} = $props();

const plan = $derived(summary.plan);
const status = $derived(planStatus(plan));
const price = $derived(summaryPlanPrice(summary));
const files = $derived("files_at" in plan ? plan.files_at : null);
const canStart = $derived(summary.action === "see_plan");
const review = $derived(summary.action === "review_payment");
const unheld = $derived(plan.kind === "free" || plan.kind === "no_plan");
/**
 * Free's offer of the paid plan, under a rule of its own, so that it doesn't
 * read as what the account has.
 */
const offers = $derived(plan.kind === "free" && canStart);
</script>

<section class="top" aria-label="Plan">
  <div class="line">
    <h2>Plan <span class={["pill", status.tone]}>{status.word}</span></h2>
    {#if plan.kind === "free"}
      <p>$0</p>
    {:else if price}
      <p>{price} a month</p>
    {/if}
  </div>
  <div class={["about", { offers }]}>
    <div class="says">
      {#if offers || plan.kind === "no_plan"}
        {#if offers && price}<p class="offer">{price} a month</p>{/if}
        <p>
          {plural(summary.plan_weekly_credits, "credit")}
          a week and your own cloud computer.
        </p>
      {:else if plan.kind === "renews"}
        <p>Renews on {date(plan.at)}.</p>
      {:else if plan.kind === "ends"}
        <p>Ends on {date(plan.at)}.</p>
      {:else if plan.kind === "complimentary"}
        <p>Free until {date(plan.until)}.</p>
      {:else if plan.kind === "payment_due"}
        <p class="warn">
          {plan.failed_price
            ? `Your ${plan.failed_price} payment failed.`
            : "Your plan payment is due."}
          {plan.paused
            ? `Paused since ${date(plan.since)}.`
            : `Chat works until ${dateTime(plan.grace_until)}.`}
        </p>
      {:else if plan.kind === "apple_retrying"}
        <p class="warn">
          Apple has been retrying your payment since {date(plan.since)}.
        </p>
      {:else if plan.kind === "ended" || plan.kind === "broken"}
        <p>Ended on {date(plan.at)}.</p>
      {:else if plan.kind === "unknown"}
        <p>The plan status is unavailable.</p>
      {/if}
      {#if files !== null && (plan.kind !== "payment_due" || plan.paused)}
        <p class="warn">
          Cloud files may be deleted from {date(files)}. Your chats stay.
        </p>
      {/if}
    </div>
    {#if review || canStart}
      <button type="button" onclick={() => openPlan(canStart)}>
        {review ? "Review payment" : unheld ? "Start plan" : "Restart plan"}
      </button>
    {:else if summary.action === "add_email"}
      <a
        class="button"
        href={settingsDestination("account", ADD_EMAIL)}
        onclick={(e) => openSettings(e, "account", { id: ADD_EMAIL })}
      >
        Add email
      </a>
    {/if}
  </div>
</section>

<style>
  /* The plan: small text, under one rule, so that the big number leads. */
  .top {
    display: grid;
    gap: var(--space-2);
    padding-bottom: var(--space-4);
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-sm);
  }

  .line {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    justify-content: space-between;
    color: var(--text-strong);
  }

  .line h2 {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .line p,
  .offer {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .about {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: center;
    justify-content: space-between;
    color: var(--text-2);
  }

  .about.offers {
    margin-top: var(--space-1);
    padding-top: var(--space-3);
    border-top: 1px solid var(--border);
  }

  .says {
    display: grid;
    flex: 1 1 14rem;
    gap: var(--space-1);
    text-wrap: pretty;
  }

  .warn {
    color: var(--warn-text);
  }
</style>
