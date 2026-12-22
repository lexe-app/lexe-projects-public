<script lang="ts">
import { onMount } from "svelte";
import type { ExportParts } from "../../wasm/lexe_bot_wasm.js";

/**
 * A modal that asks what a chat's file holds besides its messages, nothing
 * ticked at first, and calls `onclose` once: with the parts chosen on
 * "Export", else with `null`. Escape, a click outside and Back cancel.
 * Usually opened through `exportChat()` in `./export`.
 */
let { onclose }: { onclose: (parts: ExportParts | null) => void } = $props();

const PARTS: { part: keyof ExportParts; name: string; line: string }[] = [
  { part: "thinking", name: "Thinking", line: "The agent's reasoning." },
  {
    part: "tools",
    name: "Tool use",
    line:
      "Each tool the agent used, with its input and result. May hold the " +
      "contents of mail and files that the chat read.",
  },
  {
    part: "instructions",
    name: "Model's instructions",
    line:
      "What the computer gives the model before the chat starts: its " +
      "instructions and its tools.",
  },
  {
    part: "details",
    name: "Technical details",
    line:
      "Each step's time and id, each answer's model and token counts, and " +
      "how each turn ended.",
  },
];

const id = $props.id();
let dialog: HTMLDialogElement;
let form: HTMLFormElement;
let parts = $state<ExportParts>({
  details: false,
  instructions: false,
  thinking: false,
  tools: false,
});

onMount(() => {
  dialog.showModal();
  form.querySelector("input")?.focus();
});

/** Enter on a box exports, as it would in a field. */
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
  aria-describedby="{id}-holds"
  onclick={closeOnBackdrop}
  onclose={() => {
    const chosen = dialog.returnValue === "export";
    onclose(chosen ? $state.snapshot(parts) : null);
  }}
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
    <p id="{id}-holds">The file holds your messages and the agent's answers.</p>
    <fieldset>
      <legend>Also include</legend>
      <div class="rows">
        {#each PARTS as { part, name, line } (part)}
          <label class="row">
            <input
              type="checkbox"
              bind:checked={parts[part]}
              onkeydown={exportOnEnter}
            />
            <span class="text">
              <span class="name">{name}</span>
              <span class="line">{line}</span>
            </span>
          </label>
        {/each}
      </div>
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

  p {
    margin: 0;
  }

  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    padding: 0 0 var(--space-2);
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  /* The parts, as the payment methods' rows are. */
  .rows {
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
    margin-top: 0.1875rem;
    cursor: inherit;
  }

  /* Clear of the box, to show beside a ticked one. */
  .row input:focus-visible {
    outline-offset: 2px;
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
