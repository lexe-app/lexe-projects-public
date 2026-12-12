<script lang="ts">
import { dispatch } from "../lib/views.svelte";

/**
 * A chat's name, being edited: Enter or leaving saves it unless it's blank
 * or the same, and Escape cancels. Calls `ondone` either way.
 */
let {
  chat,
  ondone,
}: { chat: { id: string; title: string }; ondone: () => void } = $props();

let done = false;

function finish(title: string | null) {
  if (done) return;
  done = true;
  const trimmed = title?.trim();
  if (trimmed && trimmed !== chat.title) {
    dispatch({ kind: "rename", chat: chat.id, title: trimmed });
  }
  ondone();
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
  class="rename"
  aria-label="Chat's name"
  maxlength="100"
  value={chat.title}
  {onkeydown}
  onblur={(e) => finish(e.currentTarget.value)}
  {@attach (input) => {
    input.focus();
    input.select();
  }}
/>

<style>
  .rename {
    min-height: 2.25rem;
    padding: 0 var(--space-2);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }
</style>
