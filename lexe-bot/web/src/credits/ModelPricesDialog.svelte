<script lang="ts">
import { onMount } from "svelte";
import type { ModelView } from "../../wasm/lexe_bot_wasm.js";
import Icon from "../ui/Icon.svelte";
import ModelPrices from "./ModelPrices.svelte";

/**
 * A modal dialog of the credit page's "Model prices", over a model picker.
 * It opens on mount and calls `onclose` once closed, by Close, Escape, a
 * click outside or Back, with focus back where it was, on the picker.
 */
let { models, onclose }: { models: ModelView[]; onclose: () => void } =
  $props();

const id = $props.id();
let dialog: HTMLDialogElement;
/** What had focus as the dialog opened, which it returns to. */
const opener = document.activeElement as HTMLElement | null;

onMount(() => dialog.showModal());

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
  aria-labelledby={id}
  onclick={closeOnBackdrop}
  onclose={() => {
    opener?.focus();
    onclose();
  }}
>
  <div class="panel credit-cards">
    <button
      type="button"
      class="ghost icon close"
      aria-label="Close"
      onclick={() => dialog.close()}
    >
      <Icon name="x" size={18} />
    </button>
    <ModelPrices {id} {models} />
  </div>
</dialog>

<style>
  /* app.css styles `dialog`; the padding moves inside, so a click on the
   * dialog element itself is a click on the backdrop. */
  dialog {
    width: min(34rem, calc(100vw - 2rem));
    max-height: calc(100dvh - 2rem);
    padding: 0;
  }

  .panel {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-6);
  }

  /* The dialog's title, where the card's is a quiet label. */
  .panel :global(h2.label) {
    padding-right: var(--space-8);
    color: var(--text-strong);
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .close {
    position: absolute;
    top: var(--space-3);
    right: var(--space-3);
  }

  @media (max-width: 639px) {
    .panel {
      padding: var(--space-5) var(--space-4);
    }
  }
</style>
