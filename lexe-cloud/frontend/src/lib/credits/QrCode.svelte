<script lang="ts">
import QRCode from "qrcode";

/** `text` as a QR code on a white plate, made locally, as bitcoinrouter.ai. */
let { text, size = 216 }: { text: string; size?: number } = $props();

let svg = $state("");

$effect(() => {
  let current = true;
  // A 4-module quiet zone, dark on white, so it scans on dark themes too.
  QRCode.toString(text, {
    type: "svg",
    margin: 4,
    color: { dark: "#16130f", light: "#ffffff" },
  }).then((rendered) => {
    if (current) svg = rendered;
  });
  return () => {
    current = false;
  };
});
</script>

<div class="plate" style:width="{size}px" role="img" aria-label="QR code">
  {@html svg}
</div>

<style>
  .plate {
    aspect-ratio: 1;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: #fff;
    line-height: 0;
  }

  .plate :global(svg) {
    width: 100%;
    height: 100%;
  }
</style>
