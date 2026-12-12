<script lang="ts">
import { grouped } from "./format";
import { rootSecretHex } from "./keys";

/** `R` as the user saves it, in groups of 8, with a copy button. */
let { rootSecret }: { rootSecret: Uint8Array } = $props();

const hex = $derived(rootSecretHex(rootSecret));
let copied = $state(false);

async function copy() {
  await navigator.clipboard.writeText(hex);
  copied = true;
}
</script>

<div class="secret">
  <pre>{grouped(hex)}</pre>
  <button type="button" class="secondary small" onclick={copy}
    >{copied ? "Copied" : "Copy"}</button
  >
</div>
