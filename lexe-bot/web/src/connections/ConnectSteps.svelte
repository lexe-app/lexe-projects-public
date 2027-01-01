<script lang="ts">
import { flushSync, untrack } from "svelte";
import type {
  ConnectableProvider,
  ConnectTarget,
  ErrorView,
  Grant,
  ListedConnectorView,
} from "../../wasm/lexe_bot_wasm.js";
import { sentence } from "../lib/format";
import { dispatch, views } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import {
  type ConnectStep,
  chooses,
  DISCLOSED,
  firstAsked,
  flowPanel,
  grantLabel,
  grantsLine,
  grantsPrompt,
  NEW_ACCOUNT,
  OFFERS,
  offerLine,
  PRIVACY_POLICY,
  providerName,
  stepTitle,
} from "./connections";
import {
  asksAccountName,
  listedStep,
  reachLine,
  type Step,
  serverLine,
  serviceDoes,
  serviceTitle,
  tokenAt,
  typedIn,
} from "./connectors";
import { connect, connectConnector, type FirstChat } from "./signIn";

/**
 * Connecting an account in two steps, under one heading and in one box,
 * which stay in place as the step changes and only their words do. First a
 * row per provider in `providers` and per service in `services`, with what
 * it connects and Connect, then with `services` a row that adds a server by
 * its address; then `step`, in the list's place: a provider's grants, which
 * the user ticks where there is a choice, or what the agent reaches through
 * a service, with a pasted API token where its server takes one, or a
 * server's address. Then what every connection gives and who gets it, and
 * "Agree and continue", which starts the flow, as does Enter in a field.
 * A step the core refuses opens again, saying why, with what was typed.
 * Cancel goes back to the list, and focuses the button that opened the
 * step. A step that opens takes away how the home's last flow ended.
 */
let {
  home,
  providers = [],
  services = null,
  asked = (p) => firstAsked(p.grants),
  tick = () => {},
  onstart = () => {},
  firstChat,
  step = $bindable(null),
}: {
  home: string;
  providers?: ConnectableProvider[];
  /** The services to list; `null` where the home connects none. */
  services?: ListedConnectorView[] | null;
  /** What a provider's step ticks. */
  asked?: (p: ConnectableProvider) => Grant[];
  tick?: (p: ConnectableProvider, grant: Grant, on: boolean) => void;
  /** Called as Agree closes the step to start its flow. */
  onstart?: () => void;
  /** The opening's connect line shows the steps: see `connect`. */
  firstChat?: FirstChat;
  step?: Step | null;
} = $props();

/** The token field's hint, where nobody says where to make one. */
const TOKEN_HINT =
  "Use this if the service gave you a token in place of a sign-in page.";

const id = $props.id();
// HomeFlow remounts these steps for each home and account. A submit may
// still arrive from the old form before that render.
const shownFor = untrack(() => home);
const session = views.signInSession;
function current() {
  return session && session === views.signInSession && shownFor === home;
}
const shownHome = $derived(views.homes.find((h) => h.id === home));
let section = $state<HTMLElement>();
let anotherBrowser = $state<HTMLInputElement>();
// What is typed belongs to its step: each step that takes another's place
// opens with what it carries, so a token never goes to another server.
/** A server's address and name, as typed in its step. */
let url = $derived(typedIn(step).url);
let serverName = $derived(typedIn(step).name);
/** The API token pasted in a service's step, once the user chose to. */
let token = $derived(typedIn(step).token);

// Focus goes to a step as it opens, so that a screen reader reads its
// heading, and the line of how the last flow ended goes. Untracked, as the
// home's views change with no step opening.
$effect(() => {
  if (!step) return;
  section?.focus();
  untrack(() => {
    const { kind, line } = flowPanel(shownHome?.connect.flow ?? null);
    if (kind === "choices" && line) {
      dispatch({ kind: "dismiss_connection", home });
    }
  });
});

/** What `shown` asks for, as ticked. */
function asking(shown: ConnectStep): Grant[] {
  return chooses(shown) ? asked(shown) : shown.grants;
}

/** Whether `shown` has what it needs to start. */
function ready(shown: Step): boolean {
  if (shown.kind === "provider") return asking(shown).length > 0;
  if (token !== null && !token.trim()) return false;
  if (asksAccountName(shown) && !serverName.trim()) return false;
  return shown.kind === "service" || !!url.trim();
}

/**
 * Starts the flow, and closes the step, which opens again with what was
 * typed if the core refuses it.
 */
function agree(e: SubmitEvent, shown: Step) {
  e.preventDefault();
  if (!current() || step !== shown || !ready(shown)) return;

  // Closing the step clears its inputs.
  const mode = anotherBrowser?.checked ? "manual" : "automatic";
  const typed = { url, name: serverName, token };
  step = null;
  onstart();
  const refuse = (refused: ErrorView) => {
    if (!current()) return;
    step =
      shown.kind === "provider"
        ? { ...shown, refused }
        : { ...shown, refused, typed };
  };
  if (shown.kind === "provider") {
    connect(home, shown.provider, asking(shown), mode, refuse, firstChat);
  } else {
    let target: ConnectTarget =
      shown.kind === "service"
        ? shown.target
        : {
            kind: "address",
            url: typed.url.trim(),
            name: typed.name.trim() || null,
          };
    if (target.kind === "another" && !target.name) {
      target = { ...target, name: typed.name.trim() };
    }
    const name =
      shown.kind === "service" && target.kind !== "another"
        ? shown.about.name
        : undefined;
    connectConnector(home, target, typed.token, mode, refuse, name);
  }
}

/** Shows the token's field, or takes it away, and focuses what stands. */
function useToken(on: boolean) {
  token = on ? "" : null;
  flushSync();
  document.getElementById(on ? `${id}-token` : `${id}-use-token`)?.focus();
}

function cancel(opener: string) {
  step = null;
  flushSync();
  document.getElementById(opener)?.focus();
}
</script>

<section
  class="connect"
  aria-labelledby="{id}-title"
  tabindex="-1"
  bind:this={section}
>
  <h5 id="{id}-title">
    {#if !step}
      {NEW_ACCOUNT}
    {:else if step.kind === "provider"}
      {stepTitle(step)}
    {:else}
      {serviceTitle(step)}
    {/if}
  </h5>
  {#if step}
    {@const shown = step}
    {@const refused = shown.refused && sentence(shown.refused.message)}
    {@const badUrl = shown.refused?.kind === "server_address" && refused}
    <!-- No check by the browser: the core answers in its own words. -->
    <form class="step" novalidate onsubmit={(e) => agree(e, shown)}>
      {#if shown.kind === "provider"}
        {@const grants = asking(shown)}
        {@const prompt = grantsPrompt(shown)}
        <fieldset class="box">
          {#if prompt}<legend class="row prompt">{prompt}</legend>{/if}
          {#each shown.grants as grant (grant)}
            {@const { icon } = OFFERS[grant]}
            {@const does = offerLine(grant, views.settings)}
            {@const label = grantLabel(shown.provider, grant)}
            {#if chooses(shown)}
              <label class="row grant">
                <input
                  type="checkbox"
                  class="tick"
                  checked={grants.includes(grant)}
                  aria-labelledby="{id}-{grant}"
                  aria-describedby={does ? `${id}-${grant}-does` : undefined}
                  onchange={(e) => tick(shown, grant, e.currentTarget.checked)}
                />
                <Icon name={icon} size={16} />
                <span class="name" id="{id}-{grant}">{label}</span>
                {#if does}
                  <span class="does" id="{id}-{grant}-does">{does}</span>
                {/if}
              </label>
            {:else}
              <div class="row grant">
                <Icon name={icon} size={16} />
                <span class="name">{label}</span>
                {#if does}<span class="does">{does}</span>{/if}
              </div>
            {/if}
          {/each}
        </fieldset>
      {:else}
        {@const at = tokenAt(shown, shownHome)}
        <div class="box">
          {#if shown.kind === "service"}
            {@const server = serverLine(shown.about)}
            <div class="row service">
              <p class="name">{shown.about.name}</p>
              {#if server}<p class="line">{server}</p>{/if}
              <p class="does">{serviceDoes(shown, shownHome, views.settings)}</p>
            </div>
          {:else}
            <div class="row fields">
              <div class="field">
                <label for="{id}-url">Address</label>
                <input
                  id="{id}-url"
                  type="url"
                  autocomplete="off"
                  autocapitalize="none"
                  spellcheck="false"
                  placeholder="https://mcp.example.com"
                  aria-invalid={!!badUrl}
                  aria-describedby={badUrl
                    ? `${id}-url-error ${id}-url-note`
                    : `${id}-url-note`}
                  bind:value={url}
                />
                {#if badUrl}
                  <p class="error-text" id="{id}-url-error" role="alert">
                    {badUrl}
                  </p>
                {/if}
                <p class="hint" id="{id}-url-note">
                  Only add a server you trust. Your agent reads whatever it
                  sends back and may act on it. Don't put a password or key in
                  the address: use an API token.
                </p>
              </div>
              <div class="field">
                <label for="{id}-name">Name</label>
                <input
                  id="{id}-name"
                  type="text"
                  autocomplete="off"
                  placeholder="Optional"
                  aria-describedby="{id}-name-note"
                  bind:value={serverName}
                />
                <p class="hint" id="{id}-name-note">
                  Leave empty to name it after its address.
                </p>
              </div>
              <p class="does">{serviceDoes(shown, shownHome, views.settings)}</p>
            </div>
          {/if}
          {#if asksAccountName(shown)}
            <div class="row fields">
              <div class="field">
                <label for="{id}-account-name">Account name</label>
                <input
                  id="{id}-account-name"
                  type="text"
                  autocomplete="off"
                  bind:value={serverName}
                />
              </div>
            </div>
          {/if}
          {#if at !== null}
            <div class="row token">
              {#if token === null}
                <button
                  type="button"
                  id="{id}-use-token"
                  class="ghost sm"
                  onclick={() => useToken(true)}
                >
                  Use an API token instead
                </button>
              {:else}
                <div class="field">
                  <label for="{id}-token">API token</label>
                  <!-- Not a login: no password manager is to keep it. -->
                  <input
                    id="{id}-token"
                    type="password"
                    autocomplete="off"
                    autocapitalize="none"
                    spellcheck="false"
                    data-1p-ignore
                    data-lpignore="true"
                    data-bwignore
                    aria-describedby="{id}-token-note"
                    bind:value={token}
                  />
                  <p class="hint" id="{id}-token-note">
                    {at || TOKEN_HINT}
                  </p>
                </div>
                <button
                  type="button"
                  class="ghost sm"
                  onclick={() => useToken(false)}
                >
                  Sign in instead
                </button>
              {/if}
            </div>
          {/if}
        </div>
      {/if}
      <div class="fine">
        <ul class="disclosed">
          {#each DISCLOSED as { before, bold, after } (bold)}
            <li>{before}<strong>{bold}</strong>{after}</li>
          {/each}
        </ul>
        <a href={PRIVACY_POLICY} target="_blank" rel="noreferrer">
          Privacy policy
        </a>
      </div>
      {#if token === null}
        {#key shown}
          <label class="check">
            <input
              type="checkbox"
              autocomplete="off"
              bind:this={anotherBrowser}
            />
            Use another browser
          </label>
        {/key}
      {/if}
      {#if refused && !badUrl}
        <p class="error-text" role="alert">{refused}</p>
      {/if}
      <div class="buttons">
        <button type="submit" class="sm" disabled={!ready(shown)}>
          Agree and continue
        </button>
        <button
          type="button"
          class="ghost sm"
          onclick={() => cancel(shown.opener)}
        >
          Cancel
        </button>
      </div>
    </form>
  {:else}
    <ul class="box">
      {#each providers as p (p.provider)}
        {@const name = providerName(p.provider)}
        {@const opener = `${id}-${p.provider}`}
        <li class="row provider">
          <div class="text">
            <p class="name">{name}</p>
            <p class="line">{grantsLine(p.provider, p.grants)}</p>
          </div>
          <button
            type="button"
            id={opener}
            class="secondary sm"
            aria-label="Connect a {name} account"
            onclick={() =>
              (step = {
                kind: "provider",
                provider: p.provider,
                grants: p.grants,
                again: null,
                opener,
              })}
          >
            Connect
          </button>
        </li>
      {/each}
      {#if services}
        {#each services as service (service.key)}
          {@const opener = `${id}-service-${service.key}`}
          <li class="row provider">
            <div class="text">
              <p class="name">{service.name}</p>
              <p class="line">{reachLine(service)}</p>
            </div>
            <button
              type="button"
              id={opener}
              class="secondary sm"
              aria-label="Connect {service.name}"
              onclick={() => (step = listedStep(service, opener))}
            >
              Connect
            </button>
          </li>
        {/each}
        <li class="row provider">
          <div class="text">
            <p class="name">Another service</p>
            <p class="line">Paste the address of its MCP server</p>
          </div>
          <button
            type="button"
            id="{id}-address"
            class="secondary sm"
            aria-label="Add a service by its address"
            onclick={() =>
              (step = { kind: "address", opener: `${id}-address` })}
          >
            Add
          </button>
        </li>
      {/if}
    </ul>
  {/if}
</section>

<style>
  .connect,
  .step {
    display: flex;
    flex-direction: column;
    align-self: stretch;
    gap: var(--space-2);
  }

  /* Focused by the page as a step opens: a ring only after the keyboard. */
  .connect:focus {
    outline: none;
  }

  .connect:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: var(--space-1);
  }

  h5 {
    margin: 0;
    color: var(--text-2);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
    line-height: 1.25;
  }

  /* The box, the same in both steps: its rows, ruled apart. */
  .box {
    display: flex;
    flex-direction: column;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    list-style: none;
  }

  .row {
    padding: var(--space-3) var(--space-4);
  }

  .row + .row {
    border-top: 1px solid var(--border);
  }

  /* Rounded as the box's inside, for the hover's and the focus ring's
     corners. */
  .row:first-child {
    border-top-left-radius: calc(var(--radius) - 1px);
    border-top-right-radius: calc(var(--radius) - 1px);
  }

  .row:last-child {
    border-bottom-left-radius: calc(var(--radius) - 1px);
    border-bottom-right-radius: calc(var(--radius) - 1px);
  }

  .name {
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  /* A service's or a server's: what the agent reaches, or the fields, and
     what its tools do. */
  .service {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .fields {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .token {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-2);
  }

  .token .field {
    align-self: stretch;
  }

  /* The first step: a provider's name, what it connects, and Connect. */
  .provider {
    display: flex;
    gap: var(--space-3);
    align-items: center;
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .line {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  /* Floated, the legend lays out as the box's first row, inside it. */
  .prompt {
    float: left;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  /* The tick, the icon and the name in a line, and what the grant does
     under the name. */
  .grant {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr);
    gap: var(--space-1) var(--space-2);
    align-items: center;
    transition: background var(--dur-fast) var(--ease);
  }

  div.grant {
    grid-template-columns: auto minmax(0, 1fr);
  }

  label.grant {
    cursor: pointer;
  }

  label.grant:hover {
    background: var(--surface-2);
  }

  /* The whole row is the target, so it shows the focus. */
  label.grant:has(:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }

  .grant > :global(svg) {
    color: var(--text-muted);
  }

  .does {
    grid-column: -2;
    color: var(--text-2);
    font-size: var(--fs-xs);
  }

  .service .does,
  .fields .does {
    font-size: var(--fs-sm);
  }

  /* A tick: quiet when off, filled with the accent when on. */
  .tick {
    display: grid;
    flex: none;
    place-content: center;
    width: 1rem;
    height: 1rem;
    min-height: 0;
    margin-right: var(--space-1);
    padding: 0;
    border: 1.5px solid var(--text-muted);
    /* Less round than a radio's, which is all round. */
    border-radius: 0.25rem;
    background: transparent;
    cursor: pointer;
    appearance: none;
    transition:
      background var(--dur-fast) var(--ease),
      border-color var(--dur-fast) var(--ease);
  }

  .tick::before {
    content: "";
    width: 0.75rem;
    height: 0.75rem;
    background: var(--bg);
    mask: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='black' stroke-width='3.5' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpath d='M20 6 9 17l-5-5'/%3E%3C/svg%3E")
      center / contain no-repeat;
    transform: scale(0);
    transition: transform var(--dur-fast) var(--ease);
  }

  .tick:checked {
    border-color: var(--accent);
    background: var(--accent);
  }

  .tick:checked::before {
    transform: scale(1);
  }

  /* The row shows the focus in its place. */
  .tick:focus-visible {
    outline: none;
  }

  /* Where the system draws the colours, its own checkbox. */
  @media (forced-colors: active) {
    .tick {
      appearance: auto;
    }

    .tick::before {
      content: none;
    }
  }

  .fine {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-2);
    margin-top: var(--space-1);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .disclosed {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin: 0;
    padding-left: var(--space-4);
  }

  .disclosed strong {
    color: var(--text);
    font-weight: var(--fw-strong);
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }
</style>
