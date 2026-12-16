<script lang="ts">
import { onMount } from "svelte";
import * as api from "../../lib/api";
import * as credits from "../../lib/credits/api";
import { usd } from "../../lib/credits/money";
import { bearer, forgetDeleted } from "../../lib/session.svelte";

/**
 * Deletes the user's own account, in a modal dialog that says first what
 * goes with it, then forgets it on this device. `onclose` is called if the
 * dialog closes without deleting it.
 */
let { onclose }: { onclose: () => void } = $props();

let dialog: HTMLDialogElement;
/** The credit lost with the account, once read. */
let balanceCents = $state<number>();
let submitting = $state(false);
let error = $state("");

onMount(async () => {
  dialog.showModal();
  try {
    balanceCents = (await credits.getCredits(await bearer())).balance_cents;
  } catch (e) {
    error = api.errorMessage(e);
  }
});

async function submit(e: SubmitEvent) {
  e.preventDefault();
  submitting = true;
  error = "";
  try {
    await api.deleteMe(await bearer());
    forgetDeleted();
  } catch (e) {
    error = api.errorMessage(e);
  } finally {
    submitting = false;
  }
}
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="delete-title"
  oncancel={(e) => submitting && e.preventDefault()}
  {onclose}
>
  <form onsubmit={submit}>
    <h2 id="delete-title">Delete your account</h2>
    <p>
      This deletes your account and your desktop, with its disk and everything
      on it.
      {#if balanceCents !== undefined && balanceCents > 0}
        Your credit of {usd(balanceCents)} is lost.
      {/if}
      We keep your payment history. It can't be undone.
    </p>

    <div class="actions">
      <!-- Not before the credit it loses is shown. -->
      <button
        type="submit"
        class="secondary danger"
        disabled={submitting || balanceCents === undefined}
      >
        {submitting ? "Deleting…" : "Delete account"}
      </button>
      <button
        type="button"
        class="secondary"
        disabled={submitting}
        onclick={() => dialog.close()}>Cancel</button
      >
    </div>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </form>
</dialog>
