<script lang="ts">
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import FollowStripe from "./FollowStripe.svelte";
import PlanPanel from "./PlanPanel.svelte";

/**
 * A new chat's page, while the account can't run without its plan: its
 * heading, then the plan as the Plan panel shows it, whose chooser pays by
 * card or wallet alike, in place of the welcome and the composer, which
 * would take a message nothing could answer.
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
  {/if}
  <FollowStripe {credits} />
  <PlanPanel {credits} labelledby="{id}-title" />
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
</style>
