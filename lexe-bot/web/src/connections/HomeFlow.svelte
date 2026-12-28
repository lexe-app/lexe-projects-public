<script lang="ts">
import type { Snippet } from "svelte";
import type { ConnectFlowView, Secret } from "../../wasm/lexe_bot_wasm.js";
import { now } from "../lib/clock.svelte";
import { dispatch, signInOwner, views } from "../lib/views.svelte";
import Spinner from "../ui/Spinner.svelte";
import { flowPanel } from "./connections";
import { openSignIn, signInLink } from "./signInTabs";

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
}: {
  home: string;
  flow: ConnectFlowView | null;
  /** Given `focus`, which a flow's start calls, for its line to be heard. */
  choices: Snippet<[focus: () => void]>;
} = $props();

const panel = $derived(flowPanel(flow));
const owner = signInOwner(() => home);
const link = $derived(
  panel.kind === "open" ? signInLink(home, flow, now()) : null,
);
let actions = $state.raw<ReturnType<typeof signInActions> | null>(null);
let cancel = $state.raw<(() => void) | null>(null);
let status = $state<HTMLElement>();

// Until the buttons render again, their clicks belong to the old link.
$effect.pre(() => {
  const shown = owner();
  actions = shown && link ? signInActions(shown, link) : null;
  cancel = shown && (() => {
    if (owner() === shown) dispatch({ kind: "dismiss_connection", home });
  });
});

// Each link owns its feedback. A late write can't update its replacement.
function signInActions(shown: { home: string }, link: Secret) {
  const id = shown.home;
  let message = $state<string | null>("");

  function current() {
    const live = views.homes.find((h) => h.id === id)?.connect.flow;
    return owner() === shown && signInLink(id, live) === link;
  }

  return {
    get message() {
      return message;
    },
    open() {
      if (current()) openSignIn(id, link);
    },
    async copy() {
      if (message === null || !current()) return;
      message = null;
      try {
        await navigator.clipboard.writeText(link);
        if (current()) message = "Sign-in link copied.";
      } catch {
        if (current()) message = "Couldn't copy the sign-in link.";
      }
    },
  };
}
</script>

<div class="flow">
  <!-- Focused empty as a flow starts, so its line is heard once, as the
       live region's. -->
  <div class="status" aria-live="polite" tabindex="-1" bind:this={status}>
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
      {#if actions}
        {#key actions}
          <button type="button" class="sm" onclick={actions.open}>
            Open the sign-in
          </button>
          <button type="button" class="secondary sm" onclick={actions.copy}>
            Copy sign-in link
          </button>
        {/key}
      {/if}
      {#if cancel}
        <button type="button" class="ghost sm" onclick={cancel}>Cancel</button>
      {/if}
    </div>
    {#if actions}
      <div class="hint">
        Paste only into your own browser.
        <span role="status">{actions.message}</span>
      </div>
    {/if}
  {:else if views.signInSession}
    {#key owner()}
      {@render choices(() => status?.focus())}
    {/key}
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

  /* A ring only after the keyboard. */
  .status:focus {
    outline: none;
  }

  .status:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: var(--space-1);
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

  .hint {
    margin-top: var(--space-1);
  }
</style>
