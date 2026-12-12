<script lang="ts">
import type { HaltView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";

/**
 * Why the halted `home` runs nothing, and a button that starts it over once
 * the user confirms, all in the core's words. `compact` fits the sidebar.
 */
let {
  home,
  halt,
  compact = false,
}: { home: string; halt: HaltView; compact?: boolean } = $props();

async function startOver() {
  const ok = await confirmDialog({
    title: halt.title,
    body: halt.confirm,
    confirmLabel: halt.action,
  });
  if (ok) dispatch({ kind: "start_over", home });
}
</script>

<div class={["halt", compact && "compact"]}>
  <p>{halt.body}</p>
  <button
    type="button"
    class={compact ? "ghost sm" : "secondary sm"}
    onclick={startOver}
  >
    {halt.action}
  </button>
</div>

<style>
  .halt {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    align-items: flex-start;
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius);
    background: var(--bad-soft);
    color: var(--text-strong);
    font-size: var(--fs-sm);
  }

  p {
    margin: 0;
  }

  .compact {
    gap: var(--space-1);
    padding: var(--space-2);
    font-size: var(--fs-xs);
    line-height: 1.35;
  }

  /* As the sidebar's other actions under a home. */
  .compact button {
    height: 1.75rem;
    padding: 0 var(--space-2);
    margin-left: calc(-1 * var(--space-2));
    color: var(--accent);
  }
</style>
