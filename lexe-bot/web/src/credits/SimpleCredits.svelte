<script lang="ts">
import { type Snippet, tick } from "svelte";
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { now } from "../lib/clock.svelte";
import { dayAndTime, plural } from "../lib/format";
import { hasPrices } from "../lib/models";
import { router, takeFragment } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { openSettings, settingsDestination } from "../settings/open";
import { ADD_EMAIL } from "../settings/sections";
import Icon from "../ui/Icon.svelte";
import ExtraCredits from "./ExtraCredits.svelte";
import MethodsPanel from "./MethodsPanel.svelte";
import ModelPrices from "./ModelPrices.svelte";
import PlanPanel from "./PlanPanel.svelte";
import { flowPlace, isOpen, paymentPlace, places } from "./places.svelte";
import { date } from "./plan";
import { balanceLine, outReason, refillLine } from "./simple";

let { credits, activity }: { credits: CreditsView; activity: Snippet } =
  $props();

const summary = $derived(credits.summary);
const plan = $derived(summary?.plan);
const free = $derived(plan?.kind === "free");
const noPlan = $derived(plan?.kind === "no_plan");
const price = $derived(
  summary?.plan_price?.kind === "usd" ? summary.plan_price.amount : null,
);
const refill = $derived(summary ? refillLine(summary, now()) : null);
const files = $derived(plan && "files_at" in plan ? plan.files_at : null);
const manage = $derived(plan ? !free && !noPlan : !!credits.plan);
const canStart = $derived(summary?.action === "see_plan");
const canBuy = $derived(summary?.action === "buy_credits");
const review = $derived(summary?.action === "review_payment");

let planOpen = $state(false);
let methodsOpen = $state(false);
let planRow = $state<HTMLElement>();
let purchase = $state<ExtraCredits>();

$effect(() => {
  if (isOpen("plan", credits) || isOpen("retry", credits)) planOpen = true;
});

$effect(() => {
  const flow = flowPlace(credits);
  if (
    paymentPlace(credits) === "add" ||
    flow === "add" ||
    flow?.startsWith("wallet:")
  ) {
    methodsOpen = true;
  }
});

$effect(() => {
  if (router.hash === "#buy-credits" && canBuy && purchase) {
    takeFragment();
    void purchase.openForm();
  } else if (router.hash === "#manage-plan" && review) {
    takeFragment();
    void openPlan(false);
  }
});

async function openPlan(choose: boolean) {
  planOpen = true;
  if (choose) places.open.add("plan");
  await tick();
  planRow?.focus();
}
</script>

{#snippet label(text: string)}
  {text}<Icon name="chevron-down" size={16} />
{/snippet}

{#if summary && plan}
  <div class="overview">
    <p class="left">{balanceLine(summary)}</p>
    {#if summary.standing.kind === "out" &&
      summary.standing.why !== "day_spent" &&
      summary.standing.why !== "used_up"}
      <p class="refill">{outReason(summary, now())}</p>
    {/if}
    {#if refill}
      <p class="refill">{refill}</p>
    {:else if summary.standing.kind === "out" &&
      (summary.standing.why === "day_spent" ||
        summary.standing.why === "used_up")}
      <p class="refill">{outReason(summary, now())}</p>
    {/if}
    {#if summary.trial_waiting !== null}
      <p class="explain">
        Your trial's {plural(summary.trial_waiting, "credit")} will arrive on a
        later day.
      </p>
    {/if}
    {#if free && summary.computer_spent && summary.standing.kind !== "out"}
      <p class="explain">
        Your cloud computer is out of credits. Chat can continue without it.
      </p>
    {/if}
  </div>

  <section class="card purchase" aria-label="Plan">
    {#if free}
      <div class="plan-line">
        <h2>Free</h2>
        <p>$0</p>
      </div>
    {/if}

    {#if !free || canStart}
      <div class:offer={free} class="plan-content">
        <div class="plan-line">
          <h2>Plan</h2>
          {#if price}
            <p>{price} a month</p>
          {/if}
        </div>

        {#if free || noPlan}
          <p class="explain">
            {plural(summary.plan_weekly_credits, "credit")}
            a week and your own cloud computer.
          </p>
        {:else if plan.kind === "renews"}
          <p class="explain">Renews on {date(plan.at)}.</p>
        {:else if plan.kind === "ends"}
          <p class="explain">Ends on {date(plan.at)}.</p>
        {:else if plan.kind === "complimentary"}
          <p class="explain">Free until {date(plan.until)}.</p>
        {:else if plan.kind === "payment_due"}
          <div class="notice">
            <p>
              {plan.failed_price
                ? `Your ${plan.failed_price} payment failed.`
                : "Your plan payment is due."}
            </p>
            <p>
              {plan.paused
                ? `Paused since ${date(plan.since)}.`
                : `Chat works until ${dayAndTime(plan.grace_until * 1000)}.`}
            </p>
          </div>
        {:else if plan.kind === "apple_retrying"}
          <p class="notice">
            Apple has been retrying your payment since {date(plan.since)}.
          </p>
        {:else if plan.kind === "ended" || plan.kind === "broken"}
          <p class="explain">Ended on {date(plan.at)}.</p>
        {:else if plan.kind === "unknown"}
          <p class="explain">The plan status is unavailable.</p>
        {/if}

        {#if files !== null && (plan.kind !== "payment_due" || plan.paused)}
          <p class="notice">
            Cloud files may be deleted from {date(files)}. Your chats stay.
          </p>
        {/if}

        {#if review || canStart}
          <button
            type="button"
            class="purchase-action"
            onclick={() => openPlan(canStart)}
          >
            {review ? "Review payment" : manage ? "Restart plan" : "Start plan"}
          </button>
        {/if}

        <ExtraCredits {credits} offered={canBuy} bind:this={purchase} />
      </div>
    {/if}
    {#if summary.action === "add_email"}
      <a
        class="button purchase-action"
        href={settingsDestination("account", ADD_EMAIL)}
        onclick={(e) => openSettings(e, "account", { id: ADD_EMAIL })}
      >
        Add email
      </a>
    {/if}
  </section>
{/if}

<div class="details">
  {#if summary && (manage || summary.saved > 0 || summary.owed > 0)}
    <details>
      <summary>{@render label("Credit breakdown")}</summary>
      <div class="inside explain">
        {#if manage}
          <p>
            {plural(summary.weekly_left, "weekly credit")}
            left. Unused weekly credits expire at the refill.
          </p>
        {/if}
        <p>
          {plural(summary.saved, "credit")}
          saved. Saved credits carry over and are used after weekly credits.
        </p>
        {#if summary.owed > 0}
          <p>You owe {plural(summary.owed, "credit")}.</p>
        {/if}
      </div>
    </details>
  {/if}

  <details bind:open={planOpen}>
    <summary bind:this={planRow}>
      {@render label(manage ? "Manage plan" : "Plan details")}
    </summary>
    <div class="inside"><PlanPanel {credits} /></div>
  </details>

  <details bind:open={methodsOpen}>
    <summary>{@render label("Payment methods")}</summary>
    <div class="inside"><MethodsPanel {credits} /></div>
  </details>

  {#if hasPrices(views.models)}
    <details>
      <summary>{@render label("Model prices")}</summary>
      <div class="inside">
        <p class="explain">{credits.worth}</p>
        <ModelPrices id="credit-model-prices" models={views.models} />
      </div>
    </details>
  {/if}

  <details>
    <summary>{@render label("Activity")}</summary>
    <div class="inside">{@render activity()}</div>
  </details>
</div>

<style>
.overview {
  padding: var(--space-3) 0 var(--space-2);
}

.left {
  color: var(--text-strong);
  font-size: clamp(1.875rem, 5vw, 2.5rem);
  font-weight: var(--fw-strong);
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.035em;
  line-height: 1.15;
}

.refill {
  margin-top: var(--space-2);
  color: var(--text-2);
}

.plan-line {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: var(--space-3);
  color: var(--text-strong);
}

.plan-line h2 {
  font-size: var(--fs-base);
  font-weight: var(--fw-strong);
}

.plan-line p {
  font-weight: var(--fw-label);
  font-variant-numeric: tabular-nums;
}

.card.purchase {
  display: grid;
  gap: var(--space-3);
  padding: var(--space-4);
}

.plan-content {
  display: grid;
  gap: var(--space-3);
  min-width: 0;
}

.offer {
  gap: var(--space-2);
  padding-top: var(--space-3);
  border-top: 1px solid var(--border);
}

.purchase-action {
  min-height: 2.75rem;
}

.explain {
  color: var(--text-2);
  font-size: var(--fs-sm);
}

.notice {
  color: var(--warn-text);
  font-size: var(--fs-sm);
}

.details {
  border-top: 1px solid var(--border);
}

details {
  border-bottom: 1px solid var(--border);
}

summary {
  display: flex;
  min-height: 3rem;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-2) var(--space-1);
  color: var(--text-strong);
  cursor: pointer;
  font-size: var(--fs-sm);
  font-weight: var(--fw-label);
  list-style: none;
}

summary:focus-visible {
  outline-offset: -2px;
}

summary::-webkit-details-marker {
  display: none;
}

details[open] > summary :global(svg) {
  transform: rotate(180deg);
}

.inside {
  display: grid;
  min-width: 0;
  gap: var(--space-2);
  padding-bottom: var(--space-3);
}
</style>
