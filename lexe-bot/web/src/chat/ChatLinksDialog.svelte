<script lang="ts">
import { onMount } from "svelte";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import SharedLinks from "../settings/SharedLinks.svelte";

let {
  account,
  chat,
  onclose,
}: {
  account: AccountView;
  chat: string;
  onclose: () => void;
} = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
let done: HTMLButtonElement;

onMount(() => {
  const opener = document.activeElement as HTMLElement | null;
  dialog.showModal();
  done.focus();
  return () => {
    if (opener?.isConnected) opener.focus({ preventScroll: true });
  };
});
</script>

<svelte:window onpopstate={() => dialog.close()} />

<!-- The click targets the backdrop. Escape closes the dialog natively. -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<dialog
  bind:this={dialog}
  aria-labelledby={id}
  onclick={(e) => {
    if (e.target === dialog) dialog.close();
  }}
  {onclose}
>
  <div class="panel">
    <h2 {id}>Shared links</h2>
    <div class="links">
      <SharedLinks {account} {chat} />
    </div>
    <button
      bind:this={done}
      type="button"
      class="ghost"
      onclick={() => dialog.close()}
    >
      Done
    </button>
  </div>
</dialog>

<style>
dialog {
  max-height: calc(100dvh - 2rem);
}

.panel,
.links {
  display: grid;
  gap: var(--space-4);
}

.panel {
  padding: var(--space-4);
}

h2 {
  margin: 0;
}

button {
  justify-self: end;
}
</style>
