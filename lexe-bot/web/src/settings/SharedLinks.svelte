<script lang="ts">
import type { AccountView, ShareView } from "../../wasm/lexe_bot_wasm.js";
import { when } from "../lib/format";
import { dispatch, views } from "../lib/views.svelte";
import CopyLink from "../ui/CopyLink.svelte";
import { confirmDialog } from "../ui/confirm";

/** The account's links, or the snapshots of an open chat. */
let {
  account,
  chat,
}: {
  account: AccountView;
  chat?: string;
} = $props();

const copies = $derived(
  (account.shares ?? []).filter((copy) => !chat || copy.snapshot_chat === chat),
);

async function stopSharing(share: ShareView) {
  const { file_name, id, revision, stop_notice, snapshot_chat } = share;
  const ok = await confirmDialog({
    title: snapshot_chat
      ? "Stop sharing this snapshot?"
      : `Stop sharing ${file_name}?`,
    body: `${stop_notice ?? "The link will stop working."} Anyone who already saved a copy keeps it.`,
    confirmLabel: "Stop sharing",
  });
  if (ok) dispatch({ kind: "stop_share", id, revision });
}
</script>

{#each copies as share (share.id)}
  {@const snapshot = share.snapshot_chat}
  {@const source = snapshot
    ? (views.chats.find((row) => row.id === snapshot)?.title ?? "Chat unavailable")
    : (views.homes.find((home) => home.id === share.home)?.name ?? "Home unavailable")}
  {@const published = when(share.published_at)}
  <div class="line-head">
    <div class="value">
      <p>{snapshot ? "Chat snapshot" : share.file_name}</p>
      <p class="muted small">
        {chat ? published : `${source} · ${published}`}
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
    {#if chat || views.homes.some((home) => home.shares_snapshots)}
      Open a message’s menu and choose Share snapshot.
    {:else}
      In Files, open a file’s menu and choose Share.
    {/if}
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
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .line-head + .line-head {
    border-top: 1px solid var(--border);
    padding-top: var(--space-3);
  }
</style>
