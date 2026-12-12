<script lang="ts">
import { onMount } from "svelte";
import * as api from "../../lib/api";
import { usd } from "../../lib/credits/money";
import { grouped } from "../../lib/format";
import { bearer } from "../../lib/session.svelte";

/**
 * Deletes `user`'s frozen account, in a modal dialog that says first what
 * goes with it. `onclose` gets whether it did.
 */
let {
  user,
  onclose,
}: { user: api.UserRow; onclose: (deleted: boolean) => void } = $props();

let dialog: HTMLDialogElement;
let submitting = $state(false);
let deleted = false;
let error = $state("");

onMount(() => dialog.showModal());

async function submit(e: SubmitEvent) {
  e.preventDefault();
  submitting = true;
  error = "";
  try {
    await api.deleteAccount(await bearer(), user.user_pk);
    deleted = true;
    dialog.close();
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
  onclose={() => onclose(deleted)}
>
  <form onsubmit={submit}>
    <h2 id="delete-title">Delete account</h2>
    <p class="mono small">{grouped(user.user_pk)}</p>
    <p class="muted small">{user.email ?? "No email"}.</p>
    <p>
      This deletes the account and its desktop, with its disk and everything
      on it, and closes out its balance of {usd(user.balance_cents)}. Its
      payment history is kept. It can't be undone.
    </p>

    <div class="actions">
      <button type="submit" class="secondary danger" disabled={submitting}>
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
