<script lang="ts">
/**
 * A file's or folder's name, being written in place: Enter or leaving gives
 * it to `ondone`, or null if it's blank or still `value`; Escape gives null.
 */
let {
  label,
  value = "",
  ondone,
}: {
  label: string;
  value?: string;
  ondone: (name: string | null) => void;
} = $props();

let done = false;

function finish(name: string | null) {
  if (done) return;
  done = true;
  const trimmed = name?.trim();
  ondone(trimmed && trimmed !== value ? trimmed : null);
}

function onkeydown(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
  if (e.key === "Enter") finish(e.currentTarget.value);
  if (e.key !== "Escape") return;
  // Escape cancels only this, not a drawer it's in.
  e.preventDefault();
  e.stopPropagation();
  finish(null);
}
</script>

<input
  class="name-field"
  aria-label={label}
  {value}
  {onkeydown}
  onblur={(e) => finish(e.currentTarget.value)}
  {@attach (input) => {
    input.focus();
    // The name without its ending, as a file manager selects it.
    const dot = value.lastIndexOf(".");
    input.setSelectionRange(0, dot > 0 ? dot : value.length);
  }}
/>

<style>
  .name-field {
    flex: 1;
    min-width: 0;
    min-height: 2.25rem;
    padding: 0 var(--space-2);
    font-size: var(--fs-sm);
  }
</style>
