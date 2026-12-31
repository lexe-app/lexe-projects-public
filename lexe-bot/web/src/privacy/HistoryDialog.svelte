<script lang="ts">
import PrivacyDialog from "./PrivacyDialog.svelte";

let {
  switched,
  opener,
  onclose,
}: {
  switched: boolean;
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
  <p>
    {switched
      ? "This chat was switched to a model outside a TEE. Messages sent since then carry its history there."
      : "This chat is recorded as outside a TEE, so its history may have been read there."}
    That includes attachments, summaries, tool results and any memories quoted
    in them.
  </p>
  <p>Switching to a TEE model or relocking can’t undo earlier sharing.</p>
</PrivacyDialog>
