<script lang="ts">
import type { HomeView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * Pairs this device with a machine home: the code its `lexebot` shows, and the
 * last code's error.
 */
let { home }: { home: HomeView } = $props();

const id = $props.id();
let code = $state("");

const pairing = $derived(
  home.state.kind === "unpaired" ? home.state.pairing : null,
);
const checking = $derived(pairing?.kind === "checking");
const error = $derived(pairing?.kind === "needs_code" ? pairing.error : null);

function pair(e: SubmitEvent) {
  e.preventDefault();
  dispatch({ kind: "pair", home: home.id, code });
}
</script>

<form class="pair" onsubmit={pair}>
  <label for={id}>Pairing code for {home.name}</label>
  <p class="hint" id="{id}-hint">
    Run <code>lexebot pair</code> on that computer to see its code. The code
    works for 5 minutes.
  </p>
  <div class="row">
    <input
      {id}
      class="mono"
      inputmode="numeric"
      autocomplete="one-time-code"
      placeholder="1234 5678"
      aria-invalid={!!error}
      aria-describedby="{id}-hint{error ? ` ${id}-error` : ''}"
      disabled={checking}
      bind:value={code}
    />
    <button type="submit" class="sm" disabled={checking || !code.trim()}>
      {#if checking}<Spinner size={12} /> Pairing{:else}Pair{/if}
    </button>
  </div>
  {#if error}
    <p class="error-text" id="{id}-error">{error.message}</p>
  {/if}
</form>

<style>
  .pair {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  label {
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  .row {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    margin-top: var(--space-1);
  }

  input {
    min-height: 2.25rem;
    letter-spacing: 0.08em;
  }

  .row button {
    flex: none;
    height: 2.25rem;
  }
</style>
