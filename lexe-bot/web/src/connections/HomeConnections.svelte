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
import {
  canConnect,
  connectable,
  connectionLine,
  connectionSummary,
  disconnectDialog,
  firstAsked,
  grantLabel,
  grantsIcon,
  providerName,
} from "./connections";
import Disclosure from "./Disclosure.svelte";
import HomeFlow from "./HomeFlow.svelte";

/**
 * A home's connections to the user's mail, calendar and files, in Settings:
 * each with its state and what can be done with it, and the form that
 * connects more, or why the home can't. A flow starts from the step before
 * its sign-in, which shows in the form's place.
 */
let { home }: { home: HomeView } = $props();

const id = $props.id();
const can = $derived(connectable(home));
/** What the user ticked at each provider, once they tick a box there. */
const ticked = $state<Partial<Record<ConnectionProvider, Grant[]>>>({});
/** What the step before a sign-in asks for, and the button that asked. */
let asking = $state.raw<{
  provider: ConnectionProvider;
  grants: Grant[];
  opener: string;
} | null>(null);

/** What a provider's button asks for. */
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
                    (asking = {
                      provider: connection.provider,
                      grants: connection.grants,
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
      {#if asking}
        <Disclosure home={home.id} {...asking} close={() => (asking = null)} />
      {:else if can?.kind === "unavailable"}
        <p class="hint">{can.why}</p>
      {:else if can?.providers.length}
        <fieldset class="connect">
          <legend>Connect</legend>
          {#each can.providers as p (p.provider)}
            {@const grants = asked(p)}
            {@const name = providerName(p.provider)}
            {@const opener = `${id}-${p.provider}`}
            <fieldset class="provider" aria-label={name}>
              <button
                type="button"
                id={opener}
                class="secondary sm"
                disabled={!grants.length}
                onclick={() =>
                  (asking = { provider: p.provider, grants, opener })}
              >
                Continue with {name}
              </button>
              <!-- A provider with one grant needs no box. -->
              {#if p.grants.length > 1}
                <div class="checks">
                  {#each p.grants as grant (grant)}
                    <label class="check">
                      <input
                        type="checkbox"
                        checked={grants.includes(grant)}
                        onchange={(e) => tick(p, grant, e.currentTarget.checked)}
                      />
                      {grantLabel(p.provider, grant)}
                    </label>
                  {/each}
                </div>
              {/if}
            </fieldset>
          {/each}
        </fieldset>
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

  li {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-3);
    align-items: flex-start;
  }

  li > :global(svg) {
    margin-top: 0.2rem;
    color: var(--text-muted);
  }

  .text {
    flex: 1;
    min-width: 12rem;
  }

  .address {
    color: var(--text-strong);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  .actions,
  .checks {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .disconnect {
    color: var(--bad);
  }

  /* A row per provider: its button, then its ticks in a column of their
     own. */
  .connect,
  .provider {
    display: grid;
    gap: var(--space-2) var(--space-4);
    align-items: center;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  .connect {
    grid-template-columns: max-content 1fr;
  }

  /* Floated, the legend lays out as a grid item, above the rows. */
  legend {
    grid-column: 1 / -1;
    float: left;
    padding: 0;
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  .check {
    align-items: center;
  }

  .check input {
    margin-top: 0;
  }

  .provider {
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
  }

  .checks {
    column-gap: var(--space-4);
  }
</style>
