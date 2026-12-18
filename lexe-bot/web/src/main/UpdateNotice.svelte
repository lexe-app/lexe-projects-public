<script lang="ts">
import type { HomeUpdate, RunView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, views } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import Spinner from "../ui/Spinner.svelte";

/**
 * That machine home `home` has a newer `lexebot` ready, with a button that
 * restarts the home into it, asking first while a chat of the home runs.
 * `compact` fits the sidebar, with the title alone.
 */
let {
  home,
  update,
  compact = false,
}: { home: string; update: HomeUpdate; compact?: boolean } = $props();

/** The runs of a chat's turn that a restart of its home stops. */
const RUNNING: RunView[] = ["thinking", "tool", "waiting_approval"];

async function restart() {
  if (update.restarting) return;
  const running = views.chats.some(
    (chat) => chat.home === home && RUNNING.includes(chat.run),
  );
  if (running) {
    const ok = await confirmDialog({
      title: "Restart to update?",
      body: "A chat is running on this computer. Restarting stops the chat.",
      confirmLabel: "Restart",
      danger: false,
    });
    if (!ok) return;
  }
  dispatch({ kind: "update_lexebot", home });
}
</script>

<div class={["update", compact && "compact"]}>
  <p class="title">Update ready</p>
  {#if !compact}
    <p>
      lexebot {update.release} is downloaded. Restarting takes a few seconds.
    </p>
  {/if}
  <!-- Busy, not disabled, so that focus stays on it while it works. -->
  <button
    type="button"
    class={compact ? "ghost sm" : "secondary sm"}
    aria-disabled={update.restarting}
    onclick={restart}
  >
    {#if update.restarting}
      <Spinner size={12} /> Restarting
    {:else}
      Restart to update
    {/if}
  </button>
</div>

<style>
  .update {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    align-items: flex-start;
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius);
    background: var(--accent-soft);
    color: var(--text);
    font-size: var(--fs-sm);
  }

  p {
    margin: 0;
  }

  .title {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  /* As a halted home's notice in the sidebar. */
  .compact {
    gap: var(--space-1);
    padding: var(--space-2);
    font-size: var(--fs-xs);
    line-height: 1.35;
  }

  .compact button {
    height: 1.75rem;
    padding: 0 var(--space-2);
    margin-left: calc(-1 * var(--space-2));
    color: var(--accent);
  }
</style>
