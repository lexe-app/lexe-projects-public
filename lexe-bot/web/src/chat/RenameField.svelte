<script lang="ts">
import type { BotView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, views } from "../lib/views.svelte";

/**
 * A chat's name, being edited: Enter or leaving saves it unless it's blank
 * or the same, and Escape cancels. Calls `ondone` either way. A bot's name
 * holds as much as the client says.
 */
let {
  chat,
  ondone,
}: {
  chat: { id: string; title: string; bot?: BotView | null };
  ondone: () => void;
} = $props();

const bots = $derived(chat.bot ? views.bots : null);
const maxlength = $derived(bots ? bots.max_name_chars : 100);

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
  aria-label={bots ? "Bot's name" : "Chat's name"}
  {maxlength}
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
