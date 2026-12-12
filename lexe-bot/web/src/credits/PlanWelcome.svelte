<script lang="ts">
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { followLink } from "../lib/router.svelte";
import FollowStripe from "./FollowStripe.svelte";
import PlanCard from "./PlanCard.svelte";
import { offersConnect } from "./wallet";

/**
 * A new chat's page, while the account can't run without its plan: the
 * plan, as the credit page shows it, in place of the welcome and the
 * composer, which would take a message nothing could answer.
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
</script>

<div class="plan-welcome credit-cards">
  <h2 id="{id}-title">
    {need === "start" ? "Start your plan" : "Your plan has lapsed"}
  </h2>
  {#if deleted}
    <p class="muted">{deleted}</p>
  {:else if need === "start"}
    <p class="muted">lexe.bot runs on a plan.</p>
  {/if}
  <FollowStripe {credits} />
  <PlanCard {credits} labelledby="{id}-title" />
  {#if offersConnect(credits)}
    <a class="quiet" href="/credits" onclick={(e) => followLink(e, "/credits")}>
      Pay with Bitcoin
    </a>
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
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .quiet:hover {
    color: var(--text);
  }
</style>
