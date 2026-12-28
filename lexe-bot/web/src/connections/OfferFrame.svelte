<script lang="ts">
import type { Snippet } from "svelte";
import type { OfferState } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, signInOwner, views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import type { IconName } from "../ui/icons";
import ConnectSteps from "./ConnectSteps.svelte";
import { connectable } from "./connections";
import type { Step } from "./connectors";
import HomeFlow from "./HomeFlow.svelte";

/**
 * The card of the agent's offer, by call `call`, to connect something to
 * `home`: its `title`, the agent's `reasons` and what connecting `does`,
 * once known; "Not now" and the `buttons` that open a step before the
 * sign-in, which starts the home's flow; then how `offer` says it ended.
 */
let {
  chat,
  call,
  home,
  offer,
  icon,
  title,
  reasons,
  does,
  buttons,
}: {
  chat: string;
  call: string;
  home: string;
  offer: OfferState;
  icon: IconName;
  title: string;
  reasons: (string | null)[];
  does: string | null;
  /** Each opens its step, by `open`. */
  buttons: Snippet<[open: (step: Step) => void]>;
} = $props();

const shown = $derived(views.homes.find((h) => h.id === home));
const can = $derived(connectable(shown));

/** The step before the sign-in, in the buttons' place, while it shows. */
let step = $state.raw<Step | null>(null);
const owner = signInOwner(() => home);
$effect.pre(() => {
  owner();
  step = null;
});

function notNow() {
  dispatch({ kind: "approve", chat, call, allow: false });
}
</script>

{#if offer.kind === "waiting"}
  <section class="offer" aria-labelledby="{call}-title">
    <header>
      <Icon name={icon} size={16} />
      <h3 id="{call}-title">{title}</h3>
    </header>
    {#each reasons as reason}
      {#if reason}<p class="reason">{reason}</p>{/if}
    {/each}
    <!-- The step repeats it. -->
    {#if !step && does}<p class="does">{does}</p>{/if}
    <HomeFlow {home} flow={shown?.connect.flow ?? null}>
      {#snippet choices(focus)}
        {#if step}
          <ConnectSteps {home} onstart={focus} bind:step />
        {:else}
          <div class="choices">
            {#if can?.kind === "unavailable"}<p class="why">{can.why}</p>{/if}
            <div class="buttons">
              <button type="button" class="secondary sm" onclick={notNow}>
                Not now
              </button>
              {@render buttons((opened) => (step = opened))}
            </div>
          </div>
        {/if}
      {/snippet}
    </HomeFlow>
  </section>
{:else}
  <p class="settled">
    {#if offer.kind === "connected"}
      <Icon name="check" size={14} /> Connected {offer.address}
    {:else if offer.kind === "declined"}
      <Icon name="x" size={14} /> Not now
    {:else}
      Skipped
    {/if}
  </p>
{/if}

<style>
  .offer {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-sm);
  }

  header {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-strong);
  }

  h3 {
    font-size: var(--fs-sm);
  }

  .reason,
  .does,
  .why {
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .reason {
    overflow-wrap: anywhere;
  }

  .choices {
    display: flex;
    flex-direction: column;
    align-self: stretch;
    gap: var(--space-2);
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    justify-content: flex-end;
  }

  .settled {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }
</style>
