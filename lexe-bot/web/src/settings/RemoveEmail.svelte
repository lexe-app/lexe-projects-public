<script lang="ts">
import { flushSync, onMount } from "svelte";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import { signInName } from "../ui/accountNumber";
import PasswordField from "../ui/PasswordField.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * A modal dialog that removes the account's email, with its password: what
 * the account then signs in with, and the field. While the core removes it,
 * its field and buttons are off, and it can't be left; it closes once the
 * email is gone. A refusal says why under the field, empty again. Leaving,
 * by Cancel, Escape or a click outside, sends `cancel_email_change` and
 * calls `onclose`.
 */
let { account, onclose }: { account: AccountView; onclose: () => void } =
  $props();

const id = $props.id();
let dialog: HTMLDialogElement;
/** The password as typed, emptied as it's sent. */
let password = $state("");
/** Set as a password goes, until the core answers. */
let asked = false;
const change = $derived(account.email_change);
const removing = $derived(change?.kind === "removing");
const refused = $derived(change?.kind === "refused" ? change.error : null);
/** The number on one line. */
const number = $derived(account.number.replaceAll(" ", "\u00a0"));

onMount(() => dialog.showModal());

// A refusal puts the cursor back in the field, empty since it was sent.
$effect(() => {
  if (!refused || !asked) return;
  asked = false;
  const field = "input[autocomplete=current-password]";
  dialog.querySelector<HTMLInputElement>(field)?.focus();
});

// Once the core has removed the email, the dialog closes.
let wasRemoving = false;
$effect(() => {
  const was = wasRemoving;
  wasRemoving = removing;
  if (was && !change) dialog.close();
});

/** Sends the password to the core, emptying the field first. */
function remove() {
  const typed = password;
  if (removing || !typed) return;
  password = "";
  flushSync();
  asked = true;
  dispatch({ kind: "remove_email", password: typed });
}

/** Closes on a click on the backdrop, which targets the dialog itself. */
function closeOnBackdrop(e: MouseEvent) {
  if (e.target === dialog && !removing) dialog.close();
}

function leave() {
  dispatch({ kind: "cancel_email_change" });
  onclose();
}
</script>

<!-- The click is on the backdrop; Escape closes a dialog by itself. -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<dialog
  bind:this={dialog}
  aria-labelledby="{id}-title"
  aria-describedby="{id}-lead"
  onclick={closeOnBackdrop}
  oncancel={(e) => removing && e.preventDefault()}
  onclose={leave}
>
  <!-- Enter in the field sends nothing, so removing takes the button. -->
  <form class="panel" onsubmit={(e) => e.preventDefault()}>
    <h2 id="{id}-title">Remove your email?</h2>
    <p id="{id}-lead">
      You'll sign in with your account number, {number}, and your password.
      Make sure you have the account number saved.
    </p>
    <!-- For password managers, which file a password by its account. -->
    <input
      type="text"
      autocomplete="username"
      value={signInName(account)}
      hidden
      readonly
    />
    <PasswordField
      label="Password"
      autocomplete="current-password"
      error={refused?.message ?? ""}
      disabled={removing}
      bind:value={password}
    />
    <div class="buttons">
      <button
        type="button"
        class="ghost"
        disabled={removing}
        onclick={() => dialog.close()}
      >
        Cancel
      </button>
      <!-- Busy, not disabled, so that focus stays on it while it works. -->
      <button
        type="button"
        class="danger"
        aria-disabled={removing}
        disabled={!removing && !password}
        onclick={remove}
      >
        {#if removing}<Spinner size={14} />{/if}
        Remove email
      </button>
    </div>
  </form>
</dialog>

<style>
  /* app.css styles `dialog`; the padding moves inside, so a click on the
   * dialog element itself is a click on the backdrop. */
  dialog {
    padding: 0;
  }

  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-6);
  }

  p {
    margin: 0;
  }

  .buttons {
    display: flex;
    gap: var(--space-2);
    justify-content: flex-end;
    margin-top: var(--space-2);
  }

  @media (max-width: 639px) {
    .buttons button {
      flex: 1;
      height: 2.75rem;
    }
  }
</style>
