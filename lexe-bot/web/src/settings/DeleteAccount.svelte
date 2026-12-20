<script lang="ts">
import { flushSync, onMount } from "svelte";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import { APPLE_SUBSCRIPTIONS, appleRenews } from "../credits/plan";
import { dispatch, views } from "../lib/views.svelte";
import { signInName } from "../ui/accountNumber";
import Icon from "../ui/Icon.svelte";
import PasswordField from "../ui/PasswordField.svelte";
import Spinner from "../ui/Spinner.svelte";
import {
  APPLE_KEEPS_CHARGING,
  deletedLines,
  deletingLine,
} from "./deletion";

/**
 * A modal dialog that deletes the account for good, with its password: what
 * that deletes, and the field. While the core checks the password and
 * deletes, the dialog says so, its field and buttons are off, and it can't be
 * left. A refusal says why under the field, empty again. Leaving, by Cancel,
 * Escape or a click outside, sends `dismiss_account_deletion` and calls
 * `onclose`.
 */
let { account, onclose }: { account: AccountView; onclose: () => void } =
  $props();

const id = $props.id();
let dialog: HTMLDialogElement;
/** The password as typed, emptied as it's sent. */
let password = $state("");
/** Set as a password goes, until the core answers. */
let asked = false;
const lines = $derived(deletedLines(views.homes, views.credits));
/** What the dialog says while the core works on the deletion, if it does. */
const working = $derived(deletingLine(account.deletion));
const refused = $derived(
  account.deletion?.kind === "refused" ? account.deletion.error : null,
);

onMount(() => dialog.showModal());

// A refusal puts the cursor back in the field, empty since it was sent.
$effect(() => {
  if (!refused || !asked) return;
  asked = false;
  const field = "input[autocomplete=current-password]";
  dialog.querySelector<HTMLInputElement>(field)?.focus();
});

/** Sends the password to the core, emptying the field first. */
function remove() {
  const typed = password;
  if (working || !typed) return;
  password = "";
  flushSync();
  asked = true;
  dispatch({ kind: "delete_account", password: typed });
}

/** Closes on a click on the backdrop, which targets the dialog itself. */
function closeOnBackdrop(e: MouseEvent) {
  if (e.target === dialog && !working) dialog.close();
}

function leave() {
  dispatch({ kind: "dismiss_account_deletion" });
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
  oncancel={(e) => working && e.preventDefault()}
  onclose={leave}
>
  <!-- Enter in the field sends nothing, so deleting takes the button. -->
  <form class="panel" onsubmit={(e) => e.preventDefault()}>
    <h2 id="{id}-title">Delete your account</h2>
    {#if views.credits && appleRenews(views.credits)}
      <div class="callout warn" role="note">
        <Icon name="alert" size={16} />
        <div class="apple">
          <p>{APPLE_KEEPS_CHARGING}</p>
          <a
            class="button secondary sm"
            href={APPLE_SUBSCRIPTIONS}
            target="_blank"
            rel="noopener noreferrer"
          >
            Manage subscriptions
          </a>
        </div>
      </div>
    {/if}
    <p id="{id}-lead">
      Deleting your lexe.bot account happens now and can't be undone.
    </p>
    <div>
      <h3>What is deleted</h3>
      <ul>
        {#each lines as line (line)}<li>{line}</li>{/each}
      </ul>
    </div>
    <p>
      Lexe keeps the record of your payments, under your account number alone.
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
      disabled={!!working}
      bind:value={password}
    />
    {#if working}
      <p class="working" role="status"><Spinner size={14} /> {working}</p>
    {/if}
    <div class="buttons">
      <button
        type="button"
        class="ghost"
        disabled={!!working}
        onclick={() => dialog.close()}
      >
        Cancel
      </button>
      <!-- Busy, not disabled, so that focus stays on it while it works. -->
      <button
        type="button"
        class="danger"
        aria-disabled={!!working}
        disabled={!working && !password}
        onclick={remove}
      >
        Delete account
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

  /* Apple's warning: its line, then the way to Apple's subscriptions. */
  .apple {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    align-items: flex-start;
  }

  h3 {
    margin-bottom: var(--space-2);
    font-size: var(--fs-sm);
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin: 0;
    padding-left: var(--space-5);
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
