<script lang="ts">
import { onMount } from "svelte";
import * as api from "../../lib/api";
import { parseSignedUsd, usd } from "../../lib/credits/money";
import { grouped } from "../../lib/format";
import { bearer } from "../../lib/session.svelte";

/**
 * Credits or debits `user` by hand, in a modal dialog. `onclose` gets
 * whether it did.
 */
let {
  user,
  onclose,
}: { user: api.UserRow; onclose: (adjusted: boolean) => void } = $props();

let dialog: HTMLDialogElement;
/** The dollars, as typed. */
let dollars = $state("");
let note = $state("");
let submitting = $state(false);
let adjusted = false;
let error = $state("");

const cents = $derived(parseSignedUsd(dollars));
const inRange = $derived(
  cents !== undefined && cents !== 0 && Math.abs(cents) <= api.MAX_ADJUST_CENTS,
);

onMount(() => dialog.showModal());

async function submit(e: SubmitEvent) {
  e.preventDefault();
  if (!inRange || cents === undefined || !note.trim()) return;
  submitting = true;
  error = "";
  try {
    await api.adjustCredit(await bearer(), user.user_pk, cents, note.trim());
    adjusted = true;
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
  aria-labelledby="adjust-title"
  oncancel={(e) => submitting && e.preventDefault()}
  onclose={() => onclose(adjusted)}
>
  <form onsubmit={submit}>
    <h2 id="adjust-title">Adjust credit</h2>
    <p class="mono small">{grouped(user.user_pk)}</p>
    <p class="muted small">
      {user.email ?? "No email"}. Balance {usd(user.balance_cents)}.
    </p>

    <label>
      Dollars, negative to debit
      <input
        type="text"
        inputmode="decimal"
        placeholder="25.00"
        bind:value={dollars}
        aria-invalid={dollars.trim() !== "" && !inRange}
      />
    </label>
    {#if dollars.trim() && !inRange}
      <p class="small error">
        Not zero, and at most {usd(api.MAX_ADJUST_CENTS)} either way.
      </p>
    {/if}
    <label>
      Note, which they see
      <input
        type="text"
        maxlength={api.MAX_ADJUST_NOTE_LEN}
        placeholder="Team access"
        bind:value={note}
      />
    </label>

    <div class="actions">
      <button type="submit" disabled={!inRange || !note.trim() || submitting}>
        {#if submitting}
          Adjusting…
        {:else if inRange && cents !== undefined}
          {cents > 0 ? "Credit" : "Debit"} {usd(Math.abs(cents))}
        {:else}
          Adjust
        {/if}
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
