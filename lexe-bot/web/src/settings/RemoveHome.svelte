<script lang="ts">
import { onMount } from "svelte";
import type { DeletionView, HomeView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import { confirmsName, removing } from "../main/homes";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * A modal dialog that removes machine home `home` for good, once its name is
 * typed: what that does, in the core's words, and the field. While the core
 * works, it says so and stays; a failure says why and leaves it open to try
 * again. It calls `onclose` when dismissed; once the home is gone, the page
 * that shows it closes it.
 */
let {
  home,
  deletion,
  onclose,
}: { home: HomeView; deletion: DeletionView; onclose: () => void } = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
let typed = $state("");
const working = $derived(removing(home));
const failed = $derived(
  deletion.state?.kind === "failed" ? deletion.state.error : null,
);

onMount(() => dialog.showModal());

function remove(e: SubmitEvent) {
  e.preventDefault();
  if (working || !confirmsName(typed, home)) return;
  dispatch({ kind: "delete_home", home: home.id, name: typed });
}

/** Closes on a click on the backdrop, which targets the dialog itself. */
function closeOnBackdrop(e: MouseEvent) {
  if (e.target === dialog && !working) dialog.close();
}
</script>

<!-- The click is on the backdrop; Escape closes a dialog by itself. -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<dialog
  bind:this={dialog}
  aria-labelledby="{id}-title"
  aria-describedby="{id}-body"
  onclick={closeOnBackdrop}
  oncancel={(e) => working && e.preventDefault()}
  {onclose}
>
  <form class="panel" onsubmit={remove}>
    <h2 id="{id}-title">Remove {home.name}?</h2>
    <p id="{id}-body">{deletion.warning}</p>
    <div class="field">
      <label for="{id}-name">Type the home's name to confirm</label>
      <input
        id="{id}-name"
        autocomplete="off"
        spellcheck="false"
        disabled={working}
        bind:value={typed}
      />
    </div>
    {#if failed && !working}
      <div class="callout bad" role="alert">
        <Icon name="alert" size={16} />
        <p>{failed.message}</p>
      </div>
    {/if}
    <div class="buttons">
      <button
        type="button"
        class="ghost"
        disabled={working}
        onclick={() => dialog.close()}
      >
        Cancel
      </button>
      <!-- Busy, not disabled, so that focus stays on it while it works. -->
      <button
        type="submit"
        class="danger"
        aria-disabled={working}
        disabled={!working && !confirmsName(typed, home)}
      >
        {#if working}<Spinner size={14} /> Removing…{:else}Remove{/if}
      </button>
    </div>
  </form>
</dialog>

<style>
  /* app.css styles `dialog`; the padding moves inside, so a click on the
   * dialog element itself is a click on the backdrop. */
  dialog {
    padding: 0;
  }

  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-6);
  }

  p {
    margin: 0;
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    justify-content: flex-end;
    margin-top: var(--space-2);
  }

  @media (max-width: 639px) {
    .buttons button {
      flex: 1;
      height: 2.75rem;
    }
  }
</style>
