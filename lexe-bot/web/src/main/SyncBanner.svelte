<script lang="ts">
import type { SyncState } from "../../wasm/lexe_bot_wasm.js";
import { signOut } from "../lib/actions";
import Icon from "../ui/Icon.svelte";

/**
 * Says that this device has stopped syncing for good: the server's log no
 * longer matches what this device read, so it sends and discards nothing,
 * and offers to sign out. The app says the same words.
 */
let {
  state,
  email,
}: {
  state: Extract<SyncState, { kind: "refused" }>;
  /** The account's email, which signs it back in too. */
  email: string | null;
} = $props();
</script>

<div class="sync-banner" role="alert">
  <Icon name="alert" size={18} />
  <div>
    <p class="title">This device stopped syncing</p>
    <p>{state.error.message}</p>
    <p class="muted small">
      It keeps its copy of your chats, and sends and discards nothing. To use
      the server's copy instead, sign out and sign in again; what only this
      device has will be lost.
    </p>
    <button type="button" class="secondary sm" onclick={() => signOut(email)}>
      Sign out
    </button>
  </div>
</div>

<style>
  .sync-banner {
    display: flex;
    gap: var(--space-3);
    align-items: flex-start;
    padding: var(--space-3) var(--space-5);
    border-bottom: 1px solid color-mix(in srgb, var(--bad) 30%, transparent);
    background: var(--bad-soft);
    color: var(--text-strong);
    font-size: var(--fs-sm);
  }

  .sync-banner > div {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    align-items: flex-start;
  }

  .sync-banner button {
    margin-top: var(--space-2);
  }

  .sync-banner > :global(svg) {
    margin-top: 0.1rem;
    color: var(--bad);
  }

  .title {
    font-weight: var(--fw-strong);
  }
</style>
