<script lang="ts">
import { session } from "../../lib/session.svelte";
import Dashboard from "./Dashboard.svelte";
import Welcome from "./Welcome.svelte";

/** `/app`: signup or sign-in until this device holds an account's `R`. */
</script>

{#if session.account === undefined}
  <p class="muted" role="status">Loading…</p>
{:else if session.account}
  <Dashboard account={session.account} />
{:else}
  <Welcome />
{/if}
