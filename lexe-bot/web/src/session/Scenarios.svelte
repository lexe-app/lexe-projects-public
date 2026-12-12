<script lang="ts">
import { FAKE_SCENARIOS } from "../lib/client";
import AuthLayout from "./AuthLayout.svelte";

/** In development, `?fake=<name>` for a name the fake lacks: those it has. */
let { name }: { name: string } = $props();
</script>

<AuthLayout>
  <div class="scenarios">
    <h1>The fake has no scenario “{name}”</h1>
    <p class="lead">Start it in one of these:</p>
    <ul>
      {#each Object.entries(FAKE_SCENARIOS) as [scenario, about] (scenario)}
        <li>
          <a href="?fake={scenario}"><code>{scenario}</code></a>
          <span>{about}</span>
        </li>
      {/each}
    </ul>
  </div>
</AuthLayout>

<style>
  .scenarios {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  h1 {
    font-size: var(--fs-xl);
    overflow-wrap: anywhere;
  }

  .lead {
    margin-top: calc(-1 * var(--space-3));
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  li span {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
</style>
