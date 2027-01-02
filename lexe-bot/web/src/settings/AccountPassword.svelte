<script lang="ts">
import { tick } from "svelte";
import type { AccountView, ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { checkPassword } from "../lib/client";
import { dispatch, views } from "../lib/views.svelte";
import { signInName } from "../ui/accountNumber";
import Icon from "../ui/Icon.svelte";
import PasswordField from "../ui/PasswordField.svelte";
import { focusError } from "../ui/refocus.svelte";
import Spinner from "../ui/Spinner.svelte";

/** The account's change-password form and its result. */
let {
  account,
}: {
  account: AccountView;
} = $props();

let current = $state("");
let password = $state("");
let confirm = $state("");
let checked = $state(false);
/** How the last change ended: a weak new password, or a wrong current one. */
let failed = $state<ErrorView | null>(null);
let changed = $state(false);
/** The password's form is open, from "Change password" until it changes. */
let changingPassword = $state(false);
let changePasswordButton = $state<HTMLButtonElement>();
let form = $state<HTMLFormElement>();

const mismatch = $derived(
  checked && confirm !== password ? "The passwords don't match." : "",
);
const verdict = $derived(checkPassword(password, null));

function changePassword(e: SubmitEvent) {
  e.preventDefault();
  checked = true;
  changed = false;
  if (confirm !== password) {
    void showError();
    return;
  }
  dispatch({ kind: "change_password", current, password });
}

// A change's outcome, once: its error, or the form closes.
$effect(() => {
  const outcome = views.passwordChanged;
  if (!outcome) return;
  views.passwordChanged = null;
  failed = outcome.error;
  changed = !outcome.error;
  void (changed ? closePasswordForm() : showError());
});

/** Goes to the refused form's error, once it shows. */
async function showError() {
  await tick();
  focusError(form);
}

/** Opens the password's form, at its first field. */
async function openPasswordForm() {
  changingPassword = true;
  changed = false;
  await tick();
  const field = "form.password [autocomplete=current-password]";
  document.querySelector<HTMLInputElement>(field)?.focus();
}

/** Closes the password's form, empty, and focuses the button that opens it. */
async function closePasswordForm() {
  changingPassword = false;
  current = password = confirm = "";
  checked = false;
  failed = null;
  await tick();
  changePasswordButton?.focus();
}
</script>

{#if !changingPassword}
  <div class="row">
    <button
      type="button"
      class="secondary sm"
      bind:this={changePasswordButton}
      onclick={openPasswordForm}
    >
      Change password
    </button>
    {#if changed}
      <p class="done" role="status">
        <Icon name="check" size={16} /> Password changed
      </p>
    {/if}
  </div>
{:else}
  <p class="muted small">
    Your password encrypts your account. Changing your password
    signs out your other devices, but your recovery code stays the
    same and your agent keeps running.
  </p>
  <form class="password" onsubmit={changePassword} bind:this={form}>
    <!-- For password managers, which file a password by its
      account. -->
    <input
      type="text"
      autocomplete="username"
      value={signInName(account)}
      hidden
      readonly
    />
    <PasswordField
      label="Current password"
      autocomplete="current-password"
      error={failed && failed.kind !== "password"
        ? failed.message
        : ""}
      bind:value={current}
    />
    <PasswordField
      label="New password"
      autocomplete="new-password"
      error={failed?.kind === "password" ? failed.message : ""}
      {verdict}
      bind:value={password}
    />
    <PasswordField
      label="Confirm new password"
      autocomplete="new-password"
      error={mismatch}
      bind:value={confirm}
    />
    <div class="row">
      <button
        type="submit"
        disabled={account.changing_password ||
          !current ||
          !password}
      >
        {#if account.changing_password}
          <Spinner size={14} /> Changing…
        {:else}
          Change password
        {/if}
      </button>
      <button
        type="button"
        class="ghost"
        disabled={account.changing_password}
        onclick={closePasswordForm}
      >
        Cancel
      </button>
    </div>
  </form>
{/if}

<style>
  .password {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    max-width: 24rem;
    margin-top: var(--space-2);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: center;
  }

  .done {
    display: inline-flex;
    gap: var(--space-1);
    align-items: center;
    color: var(--ok-text);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }
</style>
