<script lang="ts">
import HomeConnections from "../connections/HomeConnections.svelte";
import { dispatch, views } from "../lib/views.svelte";
import { homeStatus } from "../main/homes";

/** Chooses a home and shows the services it can connect. */
let {
  homes,
}: {
  /** The IDs of homes the client offers for this connection. */
  homes: string[];
} = $props();

let chosen = $state("");
const offered = $derived(homes.flatMap((id) => {
  const home = views.homes.find((item) => item.id === id);
  return home ? [home] : [];
}));
const home = $derived(offered.find((item) => item.id === chosen) ?? offered[0]);
const wake = $derived(
  home && !home.connect.can ? homeStatus(home, views.credits).action : null,
);
</script>

{#if home}
  {#if offered.length > 1}
    <label class="field">
      <span class="label">Connect to</span>
      <select value={home.id} onchange={(e) => (chosen = e.currentTarget.value)}>
        {#each offered as item (item.id)}
          <option value={item.id}>{item.name}</option>
        {/each}
      </select>
    </label>
  {:else}
    <p class="hint">Connect to {home.name}</p>
  {/if}
  {#if wake?.kind === "wake"}
    <button
      type="button"
      class="secondary"
      onclick={() => dispatch({ kind: "wake", home: home.id })}
    >
      {wake.label}
    </button>
  {:else if !home.connect.can}
    <p class="hint" role="status">Waiting for {home.name} to show what it can connect.</p>
  {/if}
  {#key home.id}
    <HomeConnections {home} place={{ kind: "offers" }} />
  {/key}
{:else}
  <p class="hint">No home is available to connect a service.</p>
{/if}
