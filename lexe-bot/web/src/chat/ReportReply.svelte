<script lang="ts">
import { onMount } from "svelte";
import { copyWithToast } from "../ui/clipboard";
import { REPORT, reportLink, SUPPORT_ADDRESS } from "./report";

/**
 * A modal dialog on reporting a reply by `model`, named as under the reply:
 * where to write, a link that starts the mail, and the address to copy. It
 * opens on mount and calls `onclose` once closed, by Close, Escape, a click
 * outside or Back.
 */
let { model, onclose }: { model: string; onclose: () => void } = $props();

const id = $props.id();
let dialog: HTMLDialogElement;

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
  aria-labelledby="{id}-title"
  aria-describedby="{id}-body"
  onclick={closeOnBackdrop}
  {onclose}
>
  <div class="panel">
    <h2 id="{id}-title">{REPORT.title}</h2>
    <p id="{id}-body">{REPORT.body}</p>
    <div class="buttons">
      <button type="button" class="ghost" onclick={() => dialog.close()}>
        {REPORT.close}
      </button>
      <button
        type="button"
        class="secondary"
        onclick={() => copyWithToast(SUPPORT_ADDRESS)}
      >
        {REPORT.copy}
      </button>
      <a class="button" href={reportLink(model)}>{REPORT.write}</a>
    </div>
  </div>
</dialog>

<style>
  /* app.css styles `dialog`; the padding moves inside, so a click on the
   * dialog element itself is a click on the backdrop. */
  dialog {
    padding: 0;
  }

  .panel {
    padding: var(--space-6);
  }

  p {
    margin: 0;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    justify-content: flex-end;
    margin-top: var(--space-6);
  }

  @media (max-width: 639px) {
    .buttons > * {
      flex: 1;
      height: 2.75rem;
    }
  }
</style>
