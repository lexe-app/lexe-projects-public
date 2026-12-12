<script lang="ts">
import type { Branches } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import { switched } from "./switched";

/** `‹ 2 / 3 ›`: moves between a message's versions. */
let { chat, branches }: { chat: string; branches: Branches } = $props();

function show(node: string | null) {
  if (!node) return;
  switched.to = { chat, node };
  dispatch({ kind: "show_branch", chat, node });
}
</script>

<div class="branches">
  <button
    type="button"
    class="ghost icon sm"
    aria-label="Previous version"
    disabled={!branches.previous}
    onclick={() => show(branches.previous)}
  >
    <Icon name="chevron-left" size={16} />
  </button>
  <span aria-live="polite">
    <span class="sr-only">Version</span>
    {branches.index + 1} / {branches.count}
  </span>
  <button
    type="button"
    class="ghost icon sm"
    aria-label="Next version"
    disabled={!branches.next}
    onclick={() => show(branches.next)}
  >
    <Icon name="chevron" size={16} />
  </button>
</div>

<style>
  .branches {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }

  button {
    color: var(--text-muted);
  }
</style>
