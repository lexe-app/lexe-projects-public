<script lang="ts">
import { flushSync, onMount, tick } from "svelte";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import RecoveryCode from "../session/RecoveryCode.svelte";
import { signInName } from "../ui/accountNumber";
import PasswordField from "../ui/PasswordField.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * A modal dialog that replaces the account's recovery code, or makes its
 * first: the password, then the new code on the page that shows a new
 * account's, which the core sends once the user says it is saved. While the
 * core checks the password or sends the code, it can't be left. Leaving, by
 * Cancel, Escape or a click outside, drops a code unsent or a refusal, and
 * calls `onclose` with whether lexe.bot took the code: "maybe" once a send
 * of it went unanswered.
 */
let {
  account,
  onclose,
}: {
  account: AccountView;
  onclose: (taken: "yes" | "maybe" | null) => void;
} = $props();

const id = $props.id();
let dialog: HTMLDialogElement;
/** The password as typed, emptied as it's sent. */
let password = $state("");
/** Set as a password goes, until the core answers. */
let asked = false;
/** Set once lexe.bot took the code, which closes the dialog. */
let replaced = false;
let wasSending = false;

const change = $derived(account.recovery_change);
const first = $derived(account.no_recovery_code);
const stretching = $derived(change?.kind === "stretching");
const shown = $derived(
  change?.kind === "showing" || change?.kind === "sending" ? change : null,
);
const refused = $derived(change?.kind === "refused" ? change.error : null);

onMount(() => dialog.showModal());

// A refusal puts the cursor back in the field, empty since it was sent; a
// new code, on the box to say it is saved. The dialog may close before the
// tick.
$effect(() => {
  if (!(refused || shown) || !asked) return;
  asked = false;
  const field = refused
    ? "input[autocomplete=current-password]"
    : "input[type=checkbox]";
  tick().then(() => dialog?.querySelector<HTMLInputElement>(field)?.focus());
});

// The code sent, and no longer shown, lexe.bot took it.
$effect(() => {
  const was = wasSending;
  wasSending = change?.kind === "sending";
  if (!was || change) return;
  replaced = true;
  dialog.close();
});

/** Sends the password to the core, emptying the field first. */
function make(e: SubmitEvent) {
  e.preventDefault();
  const typed = password;
  if (stretching || !typed) return;
  password = "";
  flushSync();
  asked = true;
  dispatch({ kind: "replace_recovery_code", password: typed });
}

const working = $derived(stretching || change?.kind === "sending");

/** Closes on a click on the backdrop, which targets the dialog itself. */
function closeOnBackdrop(e: MouseEvent) {
  if (e.target === dialog && !working) dialog.close();
}

function leave() {
  const maybe = change?.kind === "showing" && change.maybe_taken;
  if (change?.kind === "showing" || change?.kind === "refused") {
    dispatch({ kind: "cancel_recovery_code" });
  }
  onclose(replaced ? "yes" : maybe ? "maybe" : null);
}
</script>

<!-- The click is on the backdrop; Escape closes a dialog by itself. -->
<!-- biome-ignore lint/a11y/useKeyWithClickEvents: as above. -->
<dialog
  bind:this={dialog}
  aria-labelledby="{id}-title"
  onclick={closeOnBackdrop}
  oncancel={(e) => working && e.preventDefault()}
  onclose={leave}
>
  {#if shown}
    <div class="panel">
      <RecoveryCode
        account={account.number}
        code={shown.code}
        email={account.email}
        replacing={{
          sending: shown.kind === "sending",
          error:
            shown.kind === "showing" ? (shown.error?.message ?? null) : null,
          maybeTaken: shown.kind === "showing" && shown.maybe_taken,
          oncancel: () => dialog.close(),
        }}
        titleId="{id}-title"
      />
    </div>
  {:else}
    <form class="panel" onsubmit={make}>
      <h2 id="{id}-title">
        {first ? "Make a recovery code" : "Replace your recovery code"}
      </h2>
      <p>
        Enter your password to make a new code.
        {#if !first}Your old code works until you save the new code.{/if}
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
        disabled={stretching}
        focus
        bind:value={password}
      />
      {#if stretching}
        <p class="working" role="status">
          <Spinner size={14} /> Checking your password…
        </p>
      {/if}
      <div class="buttons">
        <button
          type="button"
          class="ghost"
          disabled={stretching}
          onclick={() => dialog.close()}
        >
          Cancel
        </button>
        <!-- Busy, not disabled, so that focus stays on it while it works. -->
        <button
          type="submit"
          aria-disabled={stretching}
          disabled={!stretching && !password}
        >
          Make a new code
        </button>
      </div>
    </form>
  {/if}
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

  .working {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-muted);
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
