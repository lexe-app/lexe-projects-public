<script lang="ts">
import type { ShareView } from "../../wasm/lexe_bot_wasm.js";
import { copyWithToast } from "./clipboard";

let { share }: { share: ShareView } = $props();
</script>

{#if share.stopping}
  <span class="muted small" role="status"
    >Stopping… {share.stop_notice ?? ""}</span
  >
{:else}
  <!-- Only the press reads the link, which holds the key. -->
  <button
    type="button"
    class="secondary sm"
    onclick={() => copyWithToast(share.link, "Link copied")}
  >
    Copy link
  </button>
{/if}
