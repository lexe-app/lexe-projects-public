<script lang="ts">
import { type Snippet, tick } from "svelte";
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { now } from "../lib/clock.svelte";
import { plural } from "../lib/format";
import { hasPrices } from "../lib/models";
import { router, takeFragment } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import ExtraCredits from "./ExtraCredits.svelte";
import MethodsPanel from "./MethodsPanel.svelte";
import ModelPrices from "./ModelPrices.svelte";
import PlanPanel from "./PlanPanel.svelte";
import PlanTop from "./PlanTop.svelte";
import { flowPlace, isOpen, paymentPlace, places } from "./places.svelte";
import { extraLine, weeklyLine } from "./plan";
import {
  balanceLine,
  cloudComputerNotice,
  outReason,
  refillLine,
} from "./simple";
import { extraActive } from "./topUp";

let { credits, activity }: { credits: CreditsView; activity: Snippet } =
  $props();

const summary = $derived(credits.summary);
const plan = $derived(summary?.plan);
const free = $derived(plan?.kind === "free");
const noPlan = $derived(plan?.kind === "no_plan");
/** The plan's weekly credits, which say their own refill. */
const weekly = $derived(credits.plan?.allowance ?? null);
const weeklyPercent = $derived(weekly ? 100 - weekly.percent_used : 0);
const weeklySays = $derived(
  weekly && weeklyLine(weekly, summary?.refill ?? null, now()),
);
const extraSays = $derived(extraLine(credits));
const refill = $derived(
  summary?.refill?.kind === "daily" ? refillLine(summary, now()) : null,
);
/** Why the account is out, unless the page says it in another place. */
const reason = $derived.by(() => {
  if (summary?.standing.kind !== "out") return null;
  const { why } = summary.standing;
  if (why === "day_spent" && refill) return null;
  if (why === "used_up" && weekly) return null;
  if (why === "below_zero" && summary.owed > 0) return null;
  return outReason(summary, now());
});
const manage = $derived(plan ? !free && !noPlan : !!credits.plan);
const canBuy = $derived(summary?.action === "buy_credits");
const review = $derived(summary?.action === "review_payment");
/** The extra credits can't be used until there is a plan. */
const waits = $derived(summary?.standing.kind === "out" && !weekly);
/** A purchase under way shows even once no other may start. */
const buying = $derived(extraActive(credits) && isOpen("extra", credits));
const extra = $derived(
  !!summary && (summary.saved > 0 || canBuy || buying),
);

const id = $props.id();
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

{#if summary}
  <PlanTop {summary} {openPlan} />

  <div class="overview">
    <p class="left">{balanceLine(summary)}</p>
    {#if summary.owed > 0}
      <p class="refill warn">You owe {plural(summary.owed, "credit")}.</p>
    {/if}
    {#if reason}
      <p class="refill">{reason}</p>
    {/if}
    {#if refill}
      <p class="refill">{refill}</p>
    {/if}
    {#if summary.trial_waiting !== null}
      <p class="explain">
        Your trial's {plural(summary.trial_waiting, "credit")} will arrive on a
        later day.
      </p>
    {/if}
    {#if free && summary.computer_spent && summary.standing.kind !== "out"}
      <p class="explain">
        {cloudComputerNotice}
      </p>
    {/if}
  </div>

  {#if weekly || extra}
    <div class="parts">
      {#if weekly}
        <section class="part" aria-labelledby="{id}-weekly">
          <div class="fact">
            <h2 id="{id}-weekly">Weekly credits</h2>
            <p class:warn={weekly.used_up}>
              {weekly.left} <small>of {weekly.size} left</small>
            </p>
          </div>
          <div class="support">
            <div
              class="meter"
              role="progressbar"
              aria-labelledby="{id}-weekly"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={weeklyPercent}
            >
              <span style:width="{weeklyPercent}%"></span>
            </div>
            {#if weeklySays}<p>{weeklySays}</p>{/if}
          </div>
        </section>
      {/if}
      {#if extra}
        <section class="part" aria-labelledby="{id}-extra">
          <div class="fact">
            <h2 id="{id}-extra">Extra credits</h2>
            <p class:waits>{summary.saved.toLocaleString("en")}</p>
          </div>
          <div class={["support buy", { buying }]}>
            {#if extraSays}<p>{extraSays}</p>{/if}
            <ExtraCredits
              {credits}
              offered={canBuy}
              bind:this={purchase}
            />
          </div>
        </section>
      {/if}
    </div>
  {/if}
{/if}

<div class="details">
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
  text-wrap: pretty;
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

/* The two parts of the balance, each headed by its fact. */
.parts {
  display: grid;
  gap: var(--space-3);
}

.part {
  min-width: 0;
  /* The header's ground ends at the corners. */
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  background: var(--surface);
}

.fact {
  display: flex;
  gap: var(--space-3);
  align-items: baseline;
  justify-content: space-between;
  padding: var(--space-3) var(--space-4);
  border-bottom: 1px solid var(--border);
  background: color-mix(in srgb, var(--surface-3) 50%, var(--surface));
}

.fact h2,
.fact p {
  color: var(--text-strong);
  font-size: var(--fs-xl);
  font-weight: var(--fw-strong);
  letter-spacing: -0.015em;
}

.fact p {
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

/* The week's total, beside what is left of it. */
.fact small {
  color: var(--text-2);
  font-size: var(--fs-sm);
  font-weight: 400;
  letter-spacing: normal;
}

/* Credits that can't be used until there is a plan. */
.fact .waits {
  color: var(--text-muted);
}

.refill.warn,
.fact .warn {
  color: var(--warn-text);
}

/* What supports the fact: smaller and quieter. */
.support {
  display: grid;
  gap: var(--space-2);
  padding: var(--space-4);
  color: var(--text-2);
  font-size: var(--fs-sm);
  text-wrap: pretty;
}

/* A track that shows on a panel, so that an empty bar reads as one. */
.meter {
  height: 0.375rem;
  background: var(--border);
}

/* The line, and the button at its end where there is room. */
.buy:not(.buying) {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-3) var(--space-4);
  align-items: center;
  justify-content: space-between;
}

.buy:not(.buying) > p {
  flex: 1 1 14rem;
}

/* The form stands apart from the line over it. */
.buying {
  gap: var(--space-4);
}

@media (max-width: 40rem) {
  .fact h2,
  .fact p {
    font-size: var(--fs-lg);
  }
}

.explain {
  color: var(--text-2);
  font-size: var(--fs-sm);
}

/* Further from the credits than their parts are from each other. */
.details {
  margin-top: var(--space-3);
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
