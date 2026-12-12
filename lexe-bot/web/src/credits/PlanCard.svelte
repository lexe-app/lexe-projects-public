<script lang="ts">
import { untrack } from "svelte";
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, views } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import PaymentPanel from "./PaymentPanel.svelte";
import { pay, paymentFor } from "./payment";
import { allowanceLine, type PlanAction, planBlock } from "./plan";

/**
 * The plan: where it stands, what the user may do about it, and, while it
 * is active, this week's allowance, as a bar and a reset time.
 */
let {
  credits,
  labelledby,
}: {
  credits: CreditsView;
  /** The id of a heading outside that names the card, which then has none. */
  labelledby?: string;
} = $props();

const block = $derived(planBlock(credits));
const payment = $derived(paymentFor(credits, "plan"));
const allowance = $derived(
  credits.plan?.state === "active" ? credits.plan.allowance : null,
);

/** Resuming the renewal found nothing to renew it. */
let refused = $state(false);
$effect(() => {
  if (!views.resumeRefused) return;
  views.resumeRefused = false;
  refused = true;
});
/** The plan's renewal as last read. */
let renewal = untrack(() => credits.plan?.renewal ?? null);
// The plan read again after a refusal has no renewal. One that shows again
// means a card or the wallet can renew it now, or that it renews.
$effect(() => {
  const read = credits.plan?.renewal ?? null;
  if (read !== null && read !== renewal) refused = false;
  renewal = read;
});
const resumeRefused = $derived(refused && credits.plan?.renewal !== "renews");
// Refused, the way to renew is a checkout, not the renewal's control.
const actions = $derived(
  resumeRefused
    ? block.actions.filter(({ intent }) => intent.kind !== "set_renewal")
    : block.actions,
);

async function act({ label, intent, confirm }: PlanAction) {
  if (confirm) {
    const ok = await confirmDialog({
      title: `${label}?`,
      body: confirm,
      confirmLabel: label,
      danger: false,
    });
    if (!ok) return;
  }
  if (intent.kind === "set_renewal") dispatch(intent);
  else pay(intent);
}
</script>

<section class="card plan" aria-labelledby={labelledby ?? "plan-title"}>
  {#if !labelledby}<h2 id="plan-title" class="label">Plan</h2>{/if}
  {#each block.lines as line (line)}<p>{line}</p>{/each}
  {#if resumeRefused}
    <p class="callout warn" role="alert">
      Nothing can renew the plan now. To keep it, set up a way to pay below.
    </p>
  {/if}
  {#if payment || credits.portal}
    <PaymentPanel {payment} portal={credits.portal} />
  {:else}
    {#each actions as action (action.label)}
      {@const { label, note } = action}
      <div class="action">
        <button type="button" class="secondary" onclick={() => act(action)}>
          {label}
        </button>
        {#if note}<p class="hint">{note}</p>{/if}
      </div>
    {/each}
  {/if}
  {#if allowance}
    <div class="allowance">
      <p class="label" id="allowance-title">This week's allowance</p>
      <div
        class={["meter", allowance.used_up && "warn"]}
        role="progressbar"
        aria-labelledby="allowance-title"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={allowance.percent_used}
      >
        <span style:width="{allowance.percent_used}%"></span>
      </div>
      <p class="hint">{allowanceLine(allowance)}</p>
    </div>
  {/if}
</section>

<style>
  .plan p {
    color: var(--text-strong);
  }

  .plan .hint {
    color: var(--text-muted);
  }

  .action {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: center;
    margin-top: var(--space-1);
  }

  .allowance {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-3);
    padding-top: var(--space-4);
    border-top: 1px solid var(--border);
  }
</style>
