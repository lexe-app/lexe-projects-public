<script lang="ts">
import type { Snippet } from "svelte";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import { navigate } from "../lib/router.svelte";
import { dispatch } from "../lib/views.svelte";
import { settingsPath } from "../settings/sections";
import Spinner from "../ui/Spinner.svelte";
import { computerCommands } from "./addComputer";
import { addLink, openAddLink } from "./addLink.svelte";

/**
 * Adds a computer to the account by the link that `lexebot login` shows on
 * it: what adding and pairing are, how to get the link, what the computer
 * asks, and how it ended.
 */
let {
  account,
  menuButton,
}: {
  account: AccountView;
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
} = $props();

const id = $props.id();
let link = $state("");

const attach = $derived(account.attach);
const { install, login } = computerCommands(location.origin);

function paste(e: SubmitEvent) {
  e.preventDefault();
  openAddLink(link);
  link = "";
}

function done() {
  const added = attach?.kind === "added";
  dispatch({ kind: "cancel_attach" });
  if (added) navigate(settingsPath("homes"));
}
</script>

<div class="add">
  <header class="add-head">
    {@render menuButton?.()}
    <h1>Add a computer</h1>
  </header>

  <div class="sections">
    {#if !attach}
      {#if addLink.lost}
        <p class="callout" role="alert">
          This page reloaded, so open the link again.
        </p>
      {/if}
      <div class="about">
        <p>
          <strong>Adding</strong> a computer links the computer to your
          account, so that your agent can work there. You add each computer
          once.
        </p>
        <p>
          <strong>Pairing</strong> lets one of your devices use that computer.
          Signing in to your account is not enough. This device is paired as it
          adds the computer. To pair another device, run
          <code>lexebot pair</code> on the computer. The computer then shows a
          code, which you enter in Settings on that device.
        </p>
      </div>
      <ol class="steps">
        <li>
          <p>On the computer, run:</p>
          <pre><code>{install}</code></pre>
        </li>
        <li>
          <p>Then run:</p>
          <pre><code>{login}</code></pre>
        </li>
        <li>
          <form onsubmit={paste}>
            <label for={id}>
              On this device, open the link that the computer shows, or paste
              the link here:
            </label>
            <div class="row">
              <input
                {id}
                class="mono"
                autocomplete="off"
                spellcheck="false"
                bind:value={link}
              />
              <button type="submit" disabled={!link.trim()}>Continue</button>
            </div>
          </form>
        </li>
      </ol>
    {:else if attach.kind === "opening"}
      <p class="muted" aria-busy="true">
        <Spinner size={14} /> Opening the link
      </p>
    {:else if attach.kind === "asking"}
      <h2>Add this computer to your account?</h2>
      <p class="name">{attach.name}</p>
      <p>Account <span class="mono">{account.number}</span></p>
      <p class="muted">
        A computer you add can read your chats and act as your agent. Add only
        a computer that you are setting up right now.
      </p>
      <div class="row">
        <button
          type="button"
          onclick={() => dispatch({ kind: "approve_attach" })}
        >
          Add this computer
        </button>
        <button
          type="button"
          class="secondary"
          onclick={() => dispatch({ kind: "cancel_attach" })}
        >
          Cancel
        </button>
      </div>
    {:else if attach.kind === "waiting"}
      <p role="status">
        Now look at the computer, which shows your account number,
        <strong class="mono">{account.number}</strong>. If the number matches,
        type <code>yes</code> there.
      </p>
    {:else if attach.kind === "adding"}
      <p class="muted" aria-busy="true">
        <Spinner size={14} /> Adding {attach.name}
      </p>
    {:else}
      <p role="status">
        {#if attach.kind === "added"}
          Added {attach.name}.
        {:else if attach.kind === "declined"}
          The answer on the computer wasn't yes, so nothing was added.
        {:else if attach.kind === "expired"}
          This link is invalid or has expired. Run <code>{login}</code> again
          on the computer.
        {:else}
          {attach.error.message}
        {/if}
      </p>
      <div class="row">
        <button type="button" onclick={done}>Done</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .add {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow-y: auto;
  }

  .add-head {
    display: flex;
    flex: none;
    gap: var(--space-2);
    align-items: center;
    height: 3.5rem;
    padding: 0 var(--space-5);
  }

  .add-head h1 {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .sections {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    width: 100%;
    max-width: 40rem;
    margin: 0 auto;
    padding: var(--space-4) var(--gutter) var(--space-12);
  }

  .about {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .about code {
    white-space: nowrap;
  }

  .steps {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    padding-left: var(--space-5);
  }

  .steps li {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  pre {
    overflow-x: auto;
    padding: var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface);
    font-size: var(--fs-sm);
  }

  form {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .row {
    display: flex;
    gap: var(--space-2);
    align-items: center;
  }

  .row input {
    flex: 1;
    min-width: 0;
  }

  .row button {
    flex: none;
  }

  h2 {
    font-size: var(--fs-lg);
    font-weight: var(--fw-strong);
  }

  .name {
    color: var(--text-strong);
    font-weight: var(--fw-strong);
  }

  [aria-busy="true"] {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
  }
</style>
