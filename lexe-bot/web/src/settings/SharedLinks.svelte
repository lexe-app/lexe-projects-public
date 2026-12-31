<script lang="ts">
import type { AccountView, ShareView } from "../../wasm/lexe_bot_wasm.js";
import { when } from "../lib/format";
import { dispatch, views } from "../lib/views.svelte";
import CopyLink from "../ui/CopyLink.svelte";
import { confirmDialog } from "../ui/confirm";

/** Lists the account's shared files and lets the user copy or stop their links. */
let {
  account,
}: {
  account: AccountView;
} = $props();

async function stopSharing(share: ShareView) {
  const { file_name, id, revision, stop_notice } = share;
  const ok = await confirmDialog({
    title: `Stop sharing ${file_name}?`,
    body: `${stop_notice ?? "The link will stop working."} Anyone who already saved a copy keeps it.`,
    confirmLabel: "Stop sharing",
  });
  if (ok) dispatch({ kind: "stop_share", id, revision });
}
</script>

{#each account.shares ?? [] as share (share.id)}
  {@const home = views.homes.find((h) => h.id === share.home)}
  <div class="line-head">
    <div class="value">
      <p>{share.file_name}</p>
      <p class="muted small">
        {home?.name ?? "Home unavailable"} · {when(share.published_at)}
      </p>
    </div>
    <div class="line-actions">
      <CopyLink {share} />
      {#if !share.stopping}
        <button
          type="button"
          class="secondary sm"
          onclick={() => stopSharing(share)}
        >
          Stop sharing
        </button>
      {/if}
    </div>
  </div>
{:else}
  <p class="muted small">
    In Files, open a file’s menu and choose Share.
  </p>
{/each}

<style>
  .line-head {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    align-items: center;
  }

  .value {
    flex: 1 1 auto;
    min-width: 0;
    color: var(--text-strong);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  .line-actions {
    display: flex;
    gap: var(--space-2);
  }

  .line-head + .line-head {
    border-top: 1px solid var(--border);
    padding-top: var(--space-3);
  }
</style>
