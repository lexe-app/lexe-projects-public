<script lang="ts">
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import FollowStripe from "./FollowStripe.svelte";
import PlanCard from "./PlanCard.svelte";
import { onStripe } from "./stripe";
import WalletCard from "./WalletCard.svelte";
import { offersConnect } from "./wallet";
import { walletTab } from "./walletTab";

/**
 * A new chat's page, while the account can't run without its plan: the
 * plan, as the credit page shows it, in place of the welcome and the
 * composer, which would take a message nothing could answer. To pay in
 * bitcoin, a wallet is connected in the plan's place, then pays for it.
 */
let {
  credits,
  deleted = null,
  need,
}: {
  credits: CreditsView;
  /** That the home's computer was deleted, said in place of the lead. */
  deleted?: string | null;
  /** Whether the plan is to start, or to pay what it owes on. */
  need: "start" | "come_back";
} = $props();

const id = $props.id();
/** The user asked to pay in bitcoin. */
let bitcoin = $state(false);
const connects = $derived(offersConnect(credits));
/** A wallet may pay, once connected if `connects`. */
const byWallet = $derived(
  bitcoin && (connects || credits.can.plan_by.includes("wallet")),
);

/** Shows the other way to pay, ending a wallet's flow left for the card. */
function switchWay() {
  bitcoin = !byWallet;
  if (bitcoin || !credits.connect) return;
  walletTab.drop();
  dispatch({ kind: "dismiss_connect" });
}
</script>

<div class="plan-welcome credit-cards">
  <h2 id="{id}-title">
    {need === "start" ? "Start your plan" : "Your plan has lapsed"}
  </h2>
  {#if deleted}
    <p class="muted">{deleted}</p>
  {/if}
  <FollowStripe {credits} />
  {#if byWallet && connects}
    <WalletCard {credits} labelledby="{id}-title" />
  {:else}
    <PlanCard
      {credits}
      labelledby="{id}-title"
      by={byWallet ? "wallet" : undefined}
    />
  {/if}
  <!-- One button, so that focus stays on it as the cards change. -->
  {#if byWallet || (connects && !onStripe(credits))}
    <button type="button" class="quiet" onclick={switchWay}>
      {byWallet ? "Pay by card instead" : "Pay with Bitcoin instead"}
    </button>
  {/if}
</div>

<style>
  .plan-welcome {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    max-width: 32rem;
  }

  .plan-welcome :global(.card) {
    margin-top: var(--space-2);
  }

  .quiet {
    align-self: flex-start;
    height: auto;
    padding: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--text-muted);
    font-weight: inherit;
    line-height: var(--lh-body);
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .quiet:hover {
    background: none;
    color: var(--text);
  }
</style>
