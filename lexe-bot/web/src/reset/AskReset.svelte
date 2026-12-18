<script lang="ts">
import type { ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { announce } from "../lib/announce.svelte";
import { navigate } from "../lib/router.svelte";
import { connected } from "../lib/views.svelte";
import AuthLayout from "../session/AuthLayout.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * Asks lexe.bot to mail the address typed the link that resets its
 * account. lexe.bot answers the same whether or not an account has the
 * address, so the page does too.
 */

const MAILED =
  "If an account has this address, we've mailed a link to the address.";

const id = $props.id();
let email = $state("");
let asking = $state(false);
/** How the last ask ended, until the address changes: its error, if any. */
let answer = $state<{ error: ErrorView | null } | null>(null);

const error = $derived(answer?.error ?? null);
const emailError = $derived(error?.kind === "email" ? error.message : "");
const formError = $derived(error && !emailError ? error.message : "");

async function ask(e: SubmitEvent) {
  e.preventDefault();
  if (asking) return;
  asking = true;
  answer = null;
  try {
    await (await connected()).askReset(email.trim());
    answer = { error: null };
    announce(MAILED);
  } catch (e) {
    answer = { error: e as ErrorView };
  } finally {
    asking = false;
  }
}
</script>

{#snippet link(label: string, to: string)}
  <button type="button" class="link" onclick={() => navigate(to)}>
    {label}
  </button>
{/snippet}

<AuthLayout>
  <form class="ask" onsubmit={ask} novalidate>
    <h1>Reset the account by email</h1>
    <p class="lead">
      We'll mail a link to your account's email. You keep the account number,
      plan and credits, but lose the chats and files.
    </p>

    {#if formError}
      <div class="callout bad" role="alert">
        <Icon name="alert" size={16} />
        <p>{formError}</p>
      </div>
    {/if}

    <div class="field">
      <label for="{id}-email">Email</label>
      <input
        id="{id}-email"
        type="email"
        autocomplete="email"
        aria-invalid={!!emailError}
        aria-describedby={emailError ? `${id}-email-error` : undefined}
        oninput={() => (answer = null)}
        bind:value={email}
      />
      {#if emailError}
        <p class="error-text" id="{id}-email-error">{emailError}</p>
      {/if}
    </div>

    {#if answer && !error}<p class="callout">{MAILED}</p>{/if}

    <!-- Busy, not disabled, so that focus stays on it while it asks. -->
    <button type="submit" class="wide" aria-disabled={asking}>
      {#if asking}<Spinner size={14} />{/if}
      Send the link
    </button>

    <div class="links">
      <p>Remember your password? {@render link("Sign in", "/sign-in")}</p>
      <p>
        Have your recovery code?
        {@render link("Use the code instead", "/recover")}
      </p>
    </div>
  </form>
</AuthLayout>

<style>
  .ask {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  h1 {
    font-size: var(--fs-xl);
  }

  .lead {
    margin-top: calc(-1 * var(--space-3));
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .links {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-align: center;
  }
</style>
