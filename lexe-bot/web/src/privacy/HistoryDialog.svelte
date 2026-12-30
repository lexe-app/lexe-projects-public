<script lang="ts">
import type { PrivacyLevelView } from "../../wasm/lexe_bot_wasm.js";
import PrivacyDialog from "./PrivacyDialog.svelte";

let {
  level,
  opener,
  onclose,
}: {
  level: PrivacyLevelView;
  opener?: HTMLElement;
  onclose: () => void;
} = $props();
</script>

<PrivacyDialog
  title="Who can read this chat"
  cancel="Close"
  {opener}
  oncancel={onclose}
>
  {#if level === "tee"}
    <p>So far, this chat has only used models in secure hardware.</p>
  {:else}
    <p>
      {level === "zdr"
        ? "A non-TEE host could read earlier messages."
        : "Earlier messages may have gone to an unchecked host."}
      That includes attachments, tool results and any memories quoted in them.
    </p>
    <p>Switching to a TEE model or relocking can’t undo earlier sharing.</p>
  {/if}
  <p>The lock shows the chat’s history. Check the model before you send.</p>
</PrivacyDialog>
