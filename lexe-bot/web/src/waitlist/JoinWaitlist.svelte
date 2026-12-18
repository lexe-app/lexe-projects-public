<script lang="ts">
import type { ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { announce } from "../lib/announce.svelte";
import { navigate } from "../lib/router.svelte";
import { connected } from "../lib/views.svelte";
import AuthLayout from "../session/AuthLayout.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * Joins the address typed to the waiting list for an invite. lexe.bot
 * answers the same whatever the address, so the page does too: it never
 * says whether an address is on the list.
 */

const MAILED = "Check your mail to confirm your place.";

const id = $props.id();
let email = $state("");
let joining = $state(false);
/** How the last join ended, until the address changes: its error, if any. */
let answer = $state<{ error: ErrorView | null } | null>(null);

const error = $derived(answer?.error ?? null);
const emailError = $derived(error?.kind === "email" ? error.message : "");
const formError = $derived(error && !emailError ? error.message : "");

async function join(e: SubmitEvent) {
  e.preventDefault();
  if (joining) return;
  joining = true;
  answer = null;
  try {
    await (await connected()).joinWaitlist(email.trim());
    answer = { error: null };
    announce(MAILED);
  } catch (e) {
    answer = { error: e as ErrorView };
  } finally {
    joining = false;
  }
}
</script>

{#snippet link(label: string, to: string)}
  <button type="button" class="link" onclick={() => navigate(to)}>
    {label}
  </button>
{/snippet}

<AuthLayout>
  <form class="join" onsubmit={join} novalidate>
    <h1>Join the waiting list</h1>
    <p class="lead">
      lexe.bot is invite-only for now. Confirm your address, and we'll mail
      you an invite when there is room.
    </p>

    {#if error?.kind === "signup_open"}
      <div class="callout" role="alert">
        <p>{error.message} {@render link("Create an account", "/sign-up")}</p>
      </div>
    {:else if formError}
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

    {#if answer && !error}
      <p class="callout">
        {MAILED} The link in the mail works for an hour.
      </p>
    {/if}

    <!-- Busy, not disabled, so that focus stays on it while it asks. -->
    <button type="submit" class="wide" aria-disabled={joining}>
      {#if joining}<Spinner size={14} />{/if}
      Join
    </button>

    <div class="links">
      <p>Have an invite? {@render link("Sign up", "/sign-up")}</p>
      <p>Have an account? {@render link("Sign in", "/sign-in")}</p>
    </div>
  </form>
</AuthLayout>

<style>
  .join {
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
