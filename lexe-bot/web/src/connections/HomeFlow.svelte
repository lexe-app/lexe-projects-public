<script lang="ts">
import type { Snippet } from "svelte";
import type { ConnectFlowView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import Spinner from "../ui/Spinner.svelte";
import { flowPanel } from "./connections";
import { openSignIn } from "./signIn";

/**
 * `flow`, the flow this device runs on `home` that connects an account or
 * a service, as it goes, with Cancel, and `choices` while none does: to
 * start one, or start it again, under how the last one ended. A flow is the
 * home's, so its cards and Settings all show the same one.
 */
let {
  home,
  flow,
  choices,
}: { home: string; flow: ConnectFlowView | null; choices: Snippet } = $props();

const panel = $derived(flowPanel(flow));
</script>

<div class="flow">
  <div class="status" aria-live="polite">
    {#if panel.kind === "busy"}
      <p class="busy"><Spinner size={14} /> {panel.line}</p>
    {:else if panel.kind === "open"}
      <p class="line">{panel.line}</p>
    {:else if panel.line}
      <p class="error-text">{panel.line}</p>
    {/if}
  </div>
  {#if panel.kind !== "choices"}
    <div class="buttons">
      {#if panel.kind === "open"}
        {@const { link } = panel}
        <button type="button" class="sm" onclick={() => openSignIn(link)}>
          Open the sign-in
        </button>
      {/if}
      <button
        type="button"
        class="ghost sm"
        onclick={() => dispatch({ kind: "dismiss_connection", home })}
      >
        Cancel
      </button>
    </div>
  {:else}
    {@render choices()}
  {/if}
</div>

<style>
  .flow {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
  }

  /* The live region stays while empty, to announce what comes, but takes
   * no room. */
  .status:not(:empty) {
    margin-bottom: var(--space-2);
  }

  /* How the last flow ended, set apart from the choices under it. */
  .status:has(> .error-text) {
    margin-bottom: var(--space-3);
  }

  .line {
    color: var(--text-strong);
    font-size: var(--fs-sm);
  }

  .busy {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
