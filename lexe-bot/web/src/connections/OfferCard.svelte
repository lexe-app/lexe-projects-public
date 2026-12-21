<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import ConnectSteps from "./ConnectSteps.svelte";
import {
  type ConnectStep,
  connectable,
  OFFERS,
  providerName,
} from "./connections";
import HomeFlow from "./HomeFlow.svelte";

/**
 * The agent offers to connect the user's mail or calendar to the chat's
 * home: why, in the agent's words, and what it adds to an account connected
 * already; "Not now", and a button per provider, whose step before the
 * sign-in starts the home's flow; then how the offer ended. An offer that
 * names a provider shows that one's button alone.
 */
let {
  chat,
  content,
}: {
  chat: string;
  content: Extract<BlockContent, { kind: "offer" }>;
} = $props();

const id = $props.id();
const offer = $derived(OFFERS[content.grant]);
const home = $derived(views.homes.find((h) => h.id === content.home));
const can = $derived(connectable(home));
const providers = $derived(
  can?.kind === "ready"
    ? can.providers
        .filter(
          ({ provider, grants }) =>
            grants.includes(content.grant) &&
            (!content.provider || provider === content.provider),
        )
        .map((p) => p.provider)
    : [],
);

/** The step before the sign-in, in the buttons' place, while it shows. */
let step = $state.raw<ConnectStep | null>(null);

function notNow() {
  dispatch({ kind: "approve", chat, call: content.call, allow: false });
}
</script>

{#if content.state.kind === "waiting"}
  <section class="offer" aria-labelledby="{content.call}-title">
    <header>
      <Icon name={offer.icon} size={16} />
      <h3 id="{content.call}-title">{offer.title}</h3>
    </header>
    {#if content.why}<p class="reason">{content.why}</p>{/if}
    {#if content.adds}<p class="reason">{content.adds}</p>{/if}
    <!-- The step repeats it. -->
    {#if !step}<p class="does">{offer.does}</p>{/if}
    <HomeFlow home={content.home} flow={home?.connect.flow ?? null}>
      {#snippet choices()}
        {#if step}
          <ConnectSteps home={content.home} bind:step />
        {:else}
          <div class="choices">
            {#if can?.kind === "unavailable"}<p class="why">{can.why}</p>{/if}
            <div class="buttons">
              <button type="button" class="secondary sm" onclick={notNow}>
                Not now
              </button>
              {#each providers as provider (provider)}
                <button
                  type="button"
                  id="{id}-{provider}"
                  class="sm"
                  onclick={() =>
                    (step = {
                      provider,
                      grants: [content.grant],
                      again: null,
                      opener: `${id}-${provider}`,
                    })}
                >
                  Continue with {providerName(provider)}
                </button>
              {/each}
            </div>
          </div>
        {/if}
      {/snippet}
    </HomeFlow>
  </section>
{:else}
  <p class="settled">
    {#if content.state.kind === "connected"}
      <Icon name="check" size={14} /> Connected {content.state.address}
    {:else if content.state.kind === "declined"}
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
