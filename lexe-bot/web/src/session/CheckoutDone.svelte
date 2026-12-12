<script lang="ts">
import { onMount } from "svelte";
import AuthLayout from "./AuthLayout.svelte";

/**
 * Where Stripe sends the user back to, after a payment, a checkout left
 * without paying, or the portal, alike: this tab has no account open, and
 * the tab that asked shows how it went.
 */

onMount(() => {
  // A browser lets a script close a tab that a script opened, as the web
  // app's tab opened this one for Stripe, and the person is then back on
  // the app's tab. It lets a script close any other tab, as a native app's
  // in the system browser, only while the tab's history is this page alone.
  // That tab must stay, so only a tab with more history tries. Where the
  // browser refuses, the page asks the person to close it.
  if (history.length > 1) window.close();
});
</script>

<AuthLayout>
  <div class="done">
    <h1>Back from Stripe</h1>
    <p class="lead">You can close this tab and go back to lexe.bot.</p>
  </div>
</AuthLayout>

<style>
  .done {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  h1 {
    font-size: var(--fs-xl);
  }

  .lead {
    color: var(--text-2);
  }
</style>
