<script lang="ts">
import { onMount } from "svelte";
import type { ExportDetail } from "../../wasm/lexe_bot_wasm.js";

/**
 * A modal that asks which file exporting a chat makes, Normal at first, and
 * calls `onclose` once: with the detail chosen on "Export", else with
 * `null`. Escape, a click outside and Back cancel. Usually opened through
 * `exportChat()` in `./export`.
 */
let { onclose }: { onclose: (detail: ExportDetail | null) => void } = $props();

const CHOICES: { detail: ExportDetail; name: string; line: string }[] = [
  {
    detail: "normal",
    name: "Normal",
    line: "The messages, and each tool by name.",
  },
  {
    detail: "debug",
    name: "Debug",
    line:
      "Also each tool's input and result, the model's reasoning, and its " +
      "instructions. May hold the contents of mail and files that the chat " +
      "read.",
  },
];

const id = $props.id();
let dialog: HTMLDialogElement;
let form: HTMLFormElement;
let detail = $state<ExportDetail>("normal");

onMount(() => {
  dialog.showModal();
  form.querySelector<HTMLInputElement>("input:checked")?.focus();
});

/** Enter on a choice exports, as it would in a field. */
function exportOnEnter(e: KeyboardEvent) {
  if (e.key !== "Enter") return;
  e.preventDefault();
  form.requestSubmit();
}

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
  onclick={closeOnBackdrop}
  onclose={() => onclose(dialog.returnValue === "export" ? detail : null)}
>
  <form
    bind:this={form}
    class="panel"
    onsubmit={(e) => {
      e.preventDefault();
      dialog.close("export");
    }}
  >
    <h2 id="{id}-title">Export chat</h2>
    <fieldset aria-labelledby="{id}-title">
      {#each CHOICES as choice (choice.detail)}
        <label class="row">
          <input
            type="radio"
            name={id}
            value={choice.detail}
            bind:group={detail}
            onkeydown={exportOnEnter}
          />
          <span class="text">
            <span class="name">{choice.name}</span>
            <span class="line">{choice.line}</span>
          </span>
        </label>
      {/each}
    </fieldset>
    <div class="buttons">
      <button type="button" class="ghost" onclick={() => dialog.close()}>
        Cancel
      </button>
      <button type="submit">Export</button>
    </div>
  </form>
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
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-6);
  }

  /* The choices, as the payment methods' rows are. */
  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }

  .row {
    display: flex;
    gap: var(--space-3);
    align-items: flex-start;
    padding: var(--space-3) var(--space-4);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease);
  }

  .row + .row {
    border-top: 1px solid var(--border);
  }

  .row:hover,
  .row:has(input:checked) {
    background: var(--surface-2);
  }

  /* Centred on the name's line. */
  .row input {
    flex: none;
    width: 1rem;
    height: 1rem;
    min-height: 0;
    margin: 0.25rem 0 0;
    padding: 0;
    accent-color: var(--text-strong);
    cursor: inherit;
  }

  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .name {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .line {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-wrap: pretty;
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

  @keyframes pop {
    from {
      opacity: 0;
      transform: translateY(4px) scale(0.98);
    }
  }
</style>
