<script lang="ts">
import { flushSync } from "svelte";
import type { ConnectableProvider, Grant } from "../../wasm/lexe_bot_wasm.js";
import Icon from "../ui/Icon.svelte";
import {
  type ConnectStep,
  chooses,
  DISCLOSED,
  firstAsked,
  grantLabel,
  grantsLine,
  grantsPrompt,
  NEW_ACCOUNT,
  OFFERS,
  PRIVACY_POLICY,
  providerName,
  stepTitle,
} from "./connections";
import { connect } from "./signIn";

/**
 * Connecting an account in two steps, under one heading and in one box,
 * which stay in place as the step changes and only their words do. First a
 * row per provider in `providers`, with what it can connect and Connect;
 * then `step`, in the list's place: a row per grant, which the user ticks
 * where there is a choice, what every connection gives and who gets it, and
 * "Agree and continue", which starts the flow. Cancel goes back to the
 * list, and focuses the button that opened the step.
 */
let {
  home,
  providers = [],
  asked = (p) => firstAsked(p.grants),
  tick = () => {},
  step = $bindable(null),
}: {
  home: string;
  providers?: ConnectableProvider[];
  /** What a provider's step ticks. */
  asked?: (p: ConnectableProvider) => Grant[];
  tick?: (p: ConnectableProvider, grant: Grant, on: boolean) => void;
  step?: ConnectStep | null;
} = $props();

const id = $props.id();
let section = $state<HTMLElement>();

// Focus goes to a step as it opens, so that a screen reader reads its
// heading.
$effect(() => {
  if (step) section?.focus();
});

/** What `shown` asks for, as ticked. */
function asking(shown: ConnectStep): Grant[] {
  return chooses(shown) ? asked(shown) : shown.grants;
}

function agree(shown: ConnectStep) {
  connect(home, shown.provider, asking(shown));
  step = null;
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
  <h5 id="{id}-title">{step ? stepTitle(step) : NEW_ACCOUNT}</h5>
  {#if step}
    {@const shown = step}
    {@const grants = asking(shown)}
    {@const prompt = grantsPrompt(shown)}
    <fieldset class="box">
      {#if prompt}<legend class="row prompt">{prompt}</legend>{/if}
      {#each shown.grants as grant (grant)}
        {@const offer = OFFERS[grant]}
        {@const label = grantLabel(shown.provider, grant)}
        {#if chooses(shown)}
          <label class="row grant">
            <input
              type="checkbox"
              class="tick"
              checked={grants.includes(grant)}
              aria-labelledby="{id}-{grant}"
              aria-describedby="{id}-{grant}-does"
              onchange={(e) => tick(shown, grant, e.currentTarget.checked)}
            />
            <Icon name={offer.icon} size={16} />
            <span class="name" id="{id}-{grant}">{label}</span>
            <span class="does" id="{id}-{grant}-does">{offer.does}</span>
          </label>
        {:else}
          <div class="row grant">
            <Icon name={offer.icon} size={16} />
            <span class="name">{label}</span>
            <span class="does">{offer.does}</span>
          </div>
        {/if}
      {/each}
    </fieldset>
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
    <div class="buttons">
      <button
        type="button"
        class="sm"
        disabled={!grants.length}
        onclick={() => agree(shown)}
      >
        Agree and continue
      </button>
      <button type="button" class="ghost sm" onclick={() => cancel(shown.opener)}>
        Cancel
      </button>
    </div>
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
              (step = { provider: p.provider, grants: p.grants, again: null, opener })}
          >
            Connect
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .connect {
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
