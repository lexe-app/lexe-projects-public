<script lang="ts">
import type { DiskExpiry } from "./api";
import { expiryNotice } from "./expiry";

/**
 * When the desktop's disk is deleted for want of credit, or when it was, if
 * either.
 */
let { expiry }: { expiry: DiskExpiry | undefined } = $props();
</script>

{#if expiry}
  <p class="notice expiry" role="alert">
    {expiryNotice(expiry, Date.now() / 1000)}
  </p>
{/if}

<style>
  .expiry {
    font-weight: 600;
  }
</style>
