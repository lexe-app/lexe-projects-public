<script lang="ts">
import type {
  ErrorView,
  LinkView,
  RenewalView,
} from "../../wasm/lexe_bot_wasm.js";
import { day, when } from "../lib/format";
import { navigate } from "../lib/router.svelte";
import { connected } from "../lib/views.svelte";
import AuthLayout from "../session/AuthLayout.svelte";
import AccountNumber from "../ui/AccountNumber.svelte";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * A renewal link's page: until when the account's plan is paid, and one
 * button that stops its renewal. Nothing else changes.
 */
let {
  token,
  link,
  ongone,
}: {
  token: string;
  link: LinkView;
  /** The link turned out dead as it was used. */
  ongone: (error: ErrorView) => void;
} = $props();

/** The renewal once stopped. */
let stopped = $state.raw<RenewalView | null>(null);
let stopping = $state(false);
/** Why the last stop failed. */
let error = $state.raw<ErrorView | null>(null);

const renewal = $derived(stopped ?? link.renewal);
/** When the plan's paid months end, in unix ms, if it ever had a plan. */
const paidUntil = $derived(
  renewal?.paid_until ? renewal.paid_until * 1000 : null,
);
const until = $derived(paidUntil && day(paidUntil));

async function stop() {
  if (stopping) return;
  stopping = true;
  error = null;
  try {
    stopped = await (await connected()).stopRenewal(token);
  } catch (e) {
    const failed = e as ErrorView;
    if (failed.kind === "link_gone") ongone(failed);
    else error = failed;
  } finally {
    stopping = false;
  }
}
</script>

{#snippet account()}
  account <AccountNumber number={link.account} />
{/snippet}

<AuthLayout>
  <div class="renewal">
    {#if stopped}
      <h1>Renewal stopped</h1>
      <p class="lead" role="status">
        The plan of {@render account()} runs until {until}, then ends. You can
        turn renewal back on after signing in.
      </p>
      <button type="button" class="wide" onclick={() => navigate("/sign-in")}>
        Sign in
      </button>
    {:else if renewal?.renews}
      <h1>Stop the plan's renewal</h1>
      <p class="lead">
        The plan of {@render account()} is paid until {until}, and renews then.
        Stopping the renewal deletes nothing, and you can turn the renewal back
        on after signing in.
      </p>
      {#if error}
        <div class="callout bad" role="alert">
          <Icon name="alert" size={16} />
          <p>{error.message}</p>
        </div>
      {/if}
      <!-- Busy, not disabled, so that focus stays on it while it works. -->
      <button
        type="button"
        class="wide"
        aria-disabled={stopping}
        onclick={stop}
      >
        {#if stopping}<Spinner size={14} />{/if}
        Stop renewal
      </button>
      <p class="hint">This link works until {when(link.expires_at * 1000)}.</p>
    {:else}
      <h1>Stop the plan's renewal</h1>
      <p class="lead">
        Nothing renews on this account.
        {#if paidUntil && paidUntil > Date.now()}
          The plan of {@render account()} runs until {until}, then ends.
        {/if}
      </p>
    {/if}
  </div>
</AuthLayout>

<style>
  .renewal {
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

  .hint {
    margin-top: calc(-1 * var(--space-3));
    text-align: center;
  }
</style>
