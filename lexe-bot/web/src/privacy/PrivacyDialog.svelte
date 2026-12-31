<script lang="ts">
import { onMount, type Snippet } from "svelte";

let {
  title,
  children,
  cancel,
  oncancel,
  actions,
  opener,
}: {
  title: string;
  children: Snippet;
  cancel: string;
  oncancel: () => void;
  actions?: Snippet;
  opener?: HTMLElement;
} = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
let safe: HTMLButtonElement;

onMount(() => {
  const previous = opener ?? document.activeElement;
  const modal = dialog;
  modal.showModal();
  return () => {
    modal.close();
    if (previous instanceof HTMLElement) previous.focus();
  };
});

// A new panel can remove the button that had focus.
$effect(() => {
  void title;
  safe.focus();
});

function keepFocus(event: KeyboardEvent) {
  if (event.key !== "Tab") return;
  const controls = dialog.querySelectorAll<HTMLElement>(
    "button:not(:disabled), input:not(:disabled)",
  );
  const first = controls[0];
  const last = controls[controls.length - 1];
  if (document.activeElement !== (event.shiftKey ? first : last)) return;
  event.preventDefault();
  (event.shiftKey ? last : first)?.focus();
}
</script>

<svelte:window onpopstate={oncancel} />

<dialog
  bind:this={dialog}
  aria-labelledby="{id}-title"
  aria-describedby="{id}-body"
  onclick={(event) => {
    if (event.target === dialog) oncancel();
  }}
  onkeydown={keepFocus}
  {oncancel}
>
  <div class="panel">
    <h2 id="{id}-title">{title}</h2>
    <div class="body" id="{id}-body">{@render children()}</div>
    <div class="actions">
      <button bind:this={safe} type="button" class="ghost" onclick={oncancel}>
        {cancel}
      </button>
      {@render actions?.()}
    </div>
  </div>
</dialog>

<style>
.panel,
.body {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: var(--space-3);
  overflow-wrap: anywhere;
}

.panel {
  padding: clamp(1rem, 5vw, 1.5rem);
}

.body :global(p) {
  margin: 0;
}

.actions {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  justify-content: flex-end;
}

.panel :global(button) {
  height: auto;
  min-height: 2.75rem;
  white-space: normal;
}
</style>
