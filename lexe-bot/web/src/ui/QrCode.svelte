<script lang="ts">
import { qrCode } from "../lib/client";
import { QUIET_ZONE, qrPath } from "./qr";

/**
 * `text` as a QR code to scan, named `label`: dark on white in both themes,
 * three pixels a module where the width allows. Nothing past what a code
 * holds.
 */
let { text, label }: { text: string; label: string } = $props();

const code = $derived(qrCode(text));
const side = $derived(code ? code.size + 2 * QUIET_ZONE : 0);
</script>

{#if code}
  <svg
    class="qr"
    viewBox="0 0 {side} {side}"
    style:width="{side * 3}px"
    role="img"
    aria-label={label}
    shape-rendering="crispEdges"
  >
    <rect width={side} height={side} fill="#fff" />
    <path d={qrPath(code)} fill="#000" />
  </svg>
{/if}

<style>
  .qr {
    display: block;
    max-width: 100%;
    height: auto;
    border-radius: var(--radius-sm);
  }
</style>
