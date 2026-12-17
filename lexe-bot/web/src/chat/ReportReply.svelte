<script lang="ts">
import { onMount } from "svelte";
import type { ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { connected } from "../lib/views.svelte";
import Spinner from "../ui/Spinner.svelte";
import { toast } from "../ui/toast.svelte";
import { REPORT } from "./report";

/**
 * A modal dialog that reports reply `node` to Lexe, with what the person
 * writes of it. A failure says why and leaves it open; once sent, it closes
 * and a toast says so. It opens on mount and calls `onclose` once closed, by
 * Cancel, Escape, a click outside or Back, of which only Back works while it
 * sends.
 */
let { node, onclose }: { node: string; onclose: () => void } = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
let note = $state("");
let sending = $state(false);
/** Why the last send failed. */
let failed = $state("");

onMount(() => dialog.showModal());

async function send() {
  if (sending) return;
  sending = true;
  failed = "";
  try {
    await (await connected()).reportReply(node, note);
    dialog.close();
    toast({ message: REPORT.sent, tone: "success" });
  } catch (e) {
    failed = (e as ErrorView).message;
  } finally {
    sending = false;
  }
}

/** Closes on a click on the backdrop, which targets the dialog itself. */
function closeOnBackdrop(e: MouseEvent) {
  if (e.target === dialog && !sending) dialog.close();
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
  oncancel={(e) => sending && e.preventDefault()}
  {onclose}
>
  <!-- Enter in the field starts a line, so sending takes the button. -->
  <form class="panel" onsubmit={(e) => e.preventDefault()}>
    <h2 id="{id}-title">{REPORT.title}</h2>
    <p id="{id}-body">{REPORT.body}</p>
    <div class="field">
      <label for="{id}-note">{REPORT.note}</label>
      <textarea id="{id}-note" rows="4" disabled={sending} bind:value={note}
      ></textarea>
    </div>
    {#if failed}<p class="error-text" role="alert">{failed}</p>{/if}
    <div class="buttons">
      <button
        type="button"
        class="ghost"
        disabled={sending}
        onclick={() => dialog.close()}
      >
        {REPORT.cancel}
      </button>
      <!-- Busy, not disabled, so that focus stays on it while it sends. -->
      <button type="button" aria-disabled={sending} onclick={send}>
        {#if sending}<Spinner size={14} />{/if}
        {REPORT.send}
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

  textarea {
    resize: vertical;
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
