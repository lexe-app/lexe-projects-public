<script lang="ts">
import type {
  ConnectableProvider,
  ConnectionProvider,
  ConnectionView,
  Grant,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import ConnectSteps from "./ConnectSteps.svelte";
import {
  type ConnectStep,
  canConnect,
  connectable,
  connectionLine,
  connectionSummary,
  disconnectDialog,
  firstAsked,
  grantsIcon,
} from "./connections";
import HomeFlow from "./HomeFlow.svelte";

/**
 * A home's connections to the user's mail, calendar and files, in Settings:
 * each with its state and what can be done with it, then the steps that
 * connect a new account, or why the home can't. Connect again opens the
 * step before its sign-in in the new account's place.
 */
let { home }: { home: HomeView } = $props();

const id = $props.id();
const can = $derived(connectable(home));
const providers = $derived(can?.kind === "ready" ? can.providers : []);
/** What the user ticked at each provider, once they tick there. */
const ticked = $state<Partial<Record<ConnectionProvider, Grant[]>>>({});
/** The step before a sign-in, while it shows. */
let step = $state.raw<ConnectStep | null>(null);

/** What a provider's step ticks. */
function asked(p: ConnectableProvider): Grant[] {
  return ticked[p.provider] ?? firstAsked(p.grants);
}

function tick(p: ConnectableProvider, grant: Grant, on: boolean) {
  const was = asked(p);
  ticked[p.provider] = p.grants.filter((g) =>
    g === grant ? on : was.includes(g),
  );
}

async function disconnect(connection: ConnectionView) {
  if (!(await confirmDialog(disconnectDialog(connection)))) return;
  dispatch({ kind: "disconnect", home: home.id, connection: connection.id });
}
</script>

<div class="connections">
  <h4>Connections</h4>
  {#if home.connections.length}
    <ul>
      {#each home.connections as connection (connection.id)}
        {@const { kind } = connection.state}
        {@const said = connectionLine(connection)}
        <li>
          <Icon name={grantsIcon(connection.grants)} size={16} />
          <div class="text">
            <p class="address">{connection.address}</p>
            <p class="muted small">{connectionSummary(connection)}</p>
            {#if said}
              <p class="hint">
                {said.line}
                {#if said.revoke}
                  <a href={said.revoke.href} target="_blank" rel="noreferrer">
                    {said.revoke.label}
                  </a>
                {/if}
              </p>
            {/if}
          </div>
          {#if kind === "connected" || kind === "broken"}
            <div class="actions">
              {#if kind === "broken" && canConnect(home, connection.provider)}
                {@const opener = `${id}-again-${connection.id}`}
                <button
                  type="button"
                  id={opener}
                  class="secondary sm"
                  onclick={() =>
                    (step = {
                      provider: connection.provider,
                      grants: connection.grants,
                      again: connection.address,
                      opener,
                    })}
                >
                  Connect again
                </button>
              {/if}
              <button
                type="button"
                class="ghost sm disconnect"
                onclick={() => disconnect(connection)}
              >
                Disconnect
              </button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  <HomeFlow home={home.id} flow={home.connect.flow}>
    {#snippet choices()}
      {#if can?.kind === "unavailable"}
        <p class="hint">{can.why}</p>
      {:else if providers.length}
        <ConnectSteps home={home.id} {providers} {asked} {tick} bind:step />
      {:else if can && !home.connections.length}
        <p class="hint">This home can't connect mail, calendar or files.</p>
      {/if}
    {/snippet}
  </HomeFlow>
</div>

<style>
  .connections {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding-top: var(--space-3);
    border-top: 1px solid var(--border);
    container: connections / inline-size;
  }

  h4 {
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* The icon, the words, then the buttons; under the words on a phone. */
  li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: var(--space-2) var(--space-3);
    align-items: start;
  }

  li > :global(svg) {
    margin-top: 0.15rem;
    color: var(--text-muted);
  }

  .text {
    text-wrap: pretty;
  }

  .address {
    color: var(--text-strong);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  /* Centred on the address, and Disconnect's word, past its padding and
     border, on the edge the steps' box keeps. */
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    justify-content: flex-end;
    margin-top: calc((var(--fs-sm) * 1.5 - 2rem) / 2);
  }

  .disconnect {
    color: var(--bad);
  }

  .disconnect:last-child {
    margin-right: calc(-1px - var(--space-3));
  }

  /* On a phone, each account's buttons close under it, and the accounts
     further apart, so that each button's account is plain. */
  @container connections (width < 24rem) {
    ul {
      gap: var(--space-5);
    }

    li {
      row-gap: 0;
    }

    .actions {
      grid-column: 2;
      justify-content: flex-start;
      margin-top: calc(-1 * var(--space-1));
    }

    /* A bordered button keeps clear of the words. */
    .actions:has(> .secondary) {
      margin-top: var(--space-2);
    }

    .disconnect:last-child {
      margin-right: 0;
    }

    /* Its word under the address. */
    .disconnect:first-child {
      margin-left: calc(-1px - var(--space-3));
    }
  }

  /* The steps, set apart from the accounts above them. */
  ul + :global(.flow) {
    margin-top: var(--space-3);
  }
</style>
