<script lang="ts">
import { onMount } from "svelte";
import type { ConfirmOptions } from "./confirm";

/**
 * A modal confirmation that opens on mount and calls `onclose` once, with
 * whether the user confirmed. Escape, a click outside and Back cancel.
 * Usually opened through `confirmDialog()` in `./confirm`.
 */
let {
  title,
  body,
  confirmLabel,
  cancelLabel = "Cancel",
  danger = true,
  onclose,
}: Omit<ConfirmOptions, "settled"> & {
  onclose: (confirmed: boolean) => void;
} = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
let cancelButton: HTMLButtonElement;

onMount(() => {
  dialog.showModal();
  // Cancel is the safe default for destructive actions.
  cancelButton.focus();
});

/** Closes on a click on the backdrop, which targets the dialog itself. */
function closeOnBackdrop(e: MouseEvent) {
  if (e.target === dialog) dialog.close();
}
</script>

<svelte:window onpopstate={() => dialog.close()} />

<!-- The click is on the backdrop; Escape closes a dialog by itself. -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<dialog
  bind:this={dialog}
  aria-labelledby="{id}-title"
  aria-describedby={body ? `${id}-body` : undefined}
  onclick={closeOnBackdrop}
  onclose={() => onclose(dialog.returnValue === "confirm")}
>
  <div class="panel">
    <h2 id="{id}-title">{title}</h2>
    {#if body}<p id="{id}-body">{body}</p>{/if}
    <div class="buttons">
      <button
        bind:this={cancelButton}
        type="button"
        class="ghost"
        onclick={() => dialog.close()}
      >
        {cancelLabel}
      </button>
      <button
        type="button"
        class={danger ? "danger" : ""}
        onclick={() => dialog.close("confirm")}
      >
        {confirmLabel}
      </button>
    </div>
  </div>
</dialog>

<style>
  /* app.css styles `dialog`; the padding moves inside, so a click on the
   * dialog element itself is a click on the backdrop. */
  dialog {
    padding: 0;
  }

  dialog[open] {
    animation: pop var(--dur) var(--ease);
  }

  .panel {
    padding: var(--space-6);
  }

  p {
    margin: 0;
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    justify-content: flex-end;
    margin-top: var(--space-6);
  }

  @media (max-width: 639px) {
    .buttons button {
      flex: 1;
      height: 2.75rem;
    }
  }

  @keyframes pop {
    from {
      opacity: 0;
      transform: translateY(4px) scale(0.98);
    }
  }
</style>
