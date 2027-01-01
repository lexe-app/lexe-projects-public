<script lang="ts">
import type {
  ConnectableProvider,
  ConnectionProvider,
  ConnectionView,
  ConnectorView,
  Grant,
  HomeView,
} from "../../wasm/lexe_bot_wasm.js";
import { dispatch, signInOwner, views } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import ConnectSteps from "./ConnectSteps.svelte";
import {
  canConnect,
  connectable,
  connectionLine,
  connectionSummary,
  disconnectDialog,
  firstAsked,
  grantsIcon,
} from "./connections";
import {
  againStep,
  anotherStep,
  canConnectService,
  connectorLine,
  connectorSummary,
  removeDialog,
  type Step,
  services,
  updateLine,
} from "./connectors";
import HomeFlow from "./HomeFlow.svelte";

/** One existing connection or the services a home can connect. */
let {
  home,
  place,
}: {
  home: HomeView;
  /** Limits the view to the connect choices or one existing connection. */
  place: { kind: "offers" } | { kind: "connection" | "connector"; id: string };
} = $props();

const connections = $derived.by(() => {
  if (place.kind !== "connection") return [];
  return home.connections.filter(({ id }) => id === place.id);
});
const connectors = $derived.by(() => {
  if (place.kind !== "connector") return [];
  return home.connectors.filter(({ id }) => id === place.id);
});

const id = $props.id();
const can = $derived(connectable(home));
const providers = $derived(can?.kind === "ready" ? can.providers : []);
const listed = $derived(services(home));
const settings = $derived(views.settings);
const update = $derived(updateLine(home));
/** What the user ticked at each provider, once they tick there. */
let ticked = $state<Partial<Record<ConnectionProvider, Grant[]>>>({});
/** The step before a sign-in, while it shows. */
let step = $state.raw<Step | null>(null);
const owner = signInOwner(() => home.id);
$effect.pre(() => {
  owner();
  step = null;
  ticked = {};
});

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

function openProvider(
  connection: ConnectionView,
  provider: ConnectableProvider,
  opener: string,
) {
  const change = connection.state.kind === "connected";
  if (change) {
    ticked[provider.provider] = provider.grants.filter((grant) =>
      connection.grants.includes(grant),
    );
  }
  step = {
    kind: "provider",
    provider: provider.provider,
    grants: change ? provider.grants : connection.grants,
    again: connection.address,
    change,
    opener,
  };
}

async function disconnect(connection: ConnectionView) {
  if (!(await confirmDialog(disconnectDialog(connection)))) return;
  dispatch({ kind: "disconnect", home: home.id, connection: connection.id });
}

function askAgain(connector: ConnectorView, tool: string) {
  dispatch({ kind: "ask_again", home: home.id, connector: connector.id, tool });
}

async function remove(connector: ConnectorView) {
  if (!(await confirmDialog(removeDialog(connector)))) return;
  dispatch({
    kind: "remove_connector",
    home: home.id,
    connector: connector.id,
  });
}
</script>

<div class="connections">
  {#if connections.length || connectors.length}
    <ul>
      {#each connections as connection (connection.id)}
        {@const { kind } = connection.state}
        {@const said = connectionLine(connection)}
        {@const provider = providers.find(({ provider }) => provider === connection.provider)}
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
              {#if provider && canConnect(home, connection.provider)}
                {@const opener = `${id}-again-${connection.id}`}
                <button
                  type="button"
                  id={opener}
                  class="secondary sm"
                  onclick={() => openProvider(connection, provider, opener)}
                >
                  {kind === "broken" ? "Connect again" : "Change"}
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
      {#each connectors as connector (connector.id)}
        {@const { kind } = connector.state}
        {@const said = connectorLine(connector)}
        <li>
          <Icon name="plug" size={16} />
          <div class="text">
            <p class="address">{connector.name}</p>
            <p class="muted small">{connectorSummary(connector)}</p>
            {#if said}<p class="hint">{said}</p>{/if}
            {#if connector.tool_groups.length && kind !== "removed"}
              {@const sendMode =
                connector.listed === null ? "ask" : settings?.send.mode}
              {@const showsSendHint =
                sendMode === "auto" &&
                connector.tools.some((tool) => tool.always_asks)}
              {#if showsSendHint}
                <p class="asks tools-hint">
                  {#if settings?.mode === "ask"}
                    For new chat requests, the agent asks before sending.
                    Routines set to go ahead without asking can still send with
                    eligible tools.
                  {:else}
                    For new chat requests and routine runs, the agent can send
                    without asking if the tool supports it.
                  {/if}
                </p>
              {/if}
              {#each connector.tool_groups as group (group.kind)}
                <details class="tools">
                  <summary>{group.heading}</summary>
                  {#each connector.tools.filter(
                    (tool) => tool.kind === group.kind,
                  ) as tool (tool.name)}
                    {@const named = tool.title ?? tool.name}
                    <p class="tool">
                      <span class="tool-name">{named}</span>
                      {#if tool.always_asks}
                        <span class="asks">
                          {sendMode === "ask"
                            ? "Always asks first"
                            : "‘Always allow’ unavailable"}
                        </span>
                      {:else if tool.always_allowed}
                        <span class="asks">Always allowed</span>
                        <button
                          type="button"
                          class="ghost sm"
                          aria-label="Ask again before {named}"
                          onclick={() => askAgain(connector, tool.name)}
                        >
                          Ask again
                        </button>
                      {:else if tool.asks}
                        <span class="asks">Asks first</span>
                      {/if}
                    </p>
                  {/each}
                </details>
              {/each}
            {/if}
          </div>
          {#if kind !== "removed"}
            {@const canConnect = canConnectService(home)}
            {@const another = kind === "connected" && home.connect.another_connector}
            <div class="actions">
              {#if another && canConnect}
                {@const opener = `${id}-another-${connector.id}`}
                <button
                  type="button"
                  id={opener}
                  class="secondary sm"
                  onclick={() => (step = anotherStep(connector, opener))}
                >
                  Add another account
                </button>
              {/if}
              {#if canConnect && kind === "sign_in"}
                {@const opener = `${id}-again-${connector.id}`}
                <button
                  type="button"
                  id={opener}
                  class="secondary sm"
                  aria-label="Sign in to {connector.name} again"
                  onclick={() => (step = againStep(connector, opener))}
                >
                  Sign in again
                </button>
              {/if}
              <button
                type="button"
                class="ghost sm disconnect"
                aria-label="{connector.removing
                  ? 'Disconnecting'
                  : 'Disconnect'} {connector.name}"
                disabled={connector.removing}
                onclick={() => remove(connector)}
              >
                {connector.removing ? "Disconnecting…" : "Disconnect"}
              </button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  <HomeFlow home={home.id} flow={home.connect.flow}>
    {#snippet choices(focus)}
      {#if place.kind !== "offers"}
        {#if step}
          <ConnectSteps
            home={home.id}
            providers={[]}
            services={null}
            {asked}
            {tick}
            onstart={focus}
            bind:step
          />
        {/if}
      {:else if can?.kind === "unavailable"}
        <p class="hint">{can.why}</p>
      {:else if providers.length || listed}
        <ConnectSteps
          home={home.id}
          {providers}
          services={listed}
          {asked}
          {tick}
          onstart={focus}
          bind:step
        />
      {:else if can && !home.connections.length}
        <p class="hint">{home.name} can't connect mail, calendar or files.</p>
      {/if}
      {#if update}<p class="hint">{update}</p>{/if}
    {/snippet}
  </HomeFlow>
</div>

<style>
  .connections {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    container: connections / inline-size;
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

    /* Clear of the words above them: a bordered button, and the buttons
       under a connector's tools. */
    .actions:has(> .secondary),
    .text:has(> .tools) + .actions {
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

  .tools {
    margin-top: var(--space-1);
    font-size: var(--fs-sm);
  }

  .tools summary {
    color: var(--text-2);
    cursor: pointer;
  }

  /* A tool's name, what it asks, and Ask again, on one baseline. */
  .tool {
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--space-2);
    align-items: baseline;
    margin-top: var(--space-1);
    color: var(--text-2);
    overflow-wrap: anywhere;
  }

  .asks {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .tools-hint {
    margin-top: var(--space-1);
    overflow-wrap: anywhere;
  }

  @media (max-width: 639px) {
    .tools summary {
      min-block-size: 2.75rem;
      align-content: center;
    }

    .tool button {
      height: 2.75rem;
    }
  }

  /* The steps, set apart from the accounts above them. */
  ul + :global(.flow) {
    margin-top: var(--space-3);
  }
</style>
