<script lang="ts">
import type { FakeWalletEnd } from "../../wasm/lexe_bot_wasm.js";
import { endWallet } from "../lib/client";

/**
 * In the fake's scenario `wallet_waits`, how what `waits` on a wallet ends,
 * as the wallet or its user would end it: at the top of the window, outside
 * the design.
 */
let { waits }: { waits: keyof typeof ENDS } = $props();

const ENDS = {
  connection: [
    ["approve", "Approve"],
    ["refuse", "Refuse"],
    ["expire", "Time out"],
  ],
  charge: [
    ["approve", "Pay"],
    ["refuse", "Refuse"],
  ],
  invoice: [
    ["approve", "Pay"],
    ["expire", "Time out"],
  ],
} satisfies Record<string, [FakeWalletEnd, string][]>;
</script>

{#if endWallet}
  <div class="callout fake-wallet" role="note">
    <p>Demo: what happens in the wallet?</p>
    <div class="ends">
      {#each ENDS[waits] as [end, label] (end)}
        <button
          type="button"
          class="secondary sm"
          onclick={() => endWallet?.(end)}
        >
          {label}
        </button>
      {/each}
    </div>
  </div>
{/if}

<style>
  .fake-wallet {
    position: fixed;
    z-index: 1;
    top: var(--space-2);
    right: var(--space-2);
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    align-items: center;
    max-width: calc(100% - 2 * var(--space-2));
    border: 1px solid var(--border);
    background: var(--surface);
  }

  .ends {
    display: flex;
    gap: var(--space-2);
  }
</style>
