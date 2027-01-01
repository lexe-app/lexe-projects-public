<script lang="ts">
import { tick, untrack } from "svelte";
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import EmailDialog from "./EmailDialog.svelte";
import RemoveEmail from "./RemoveEmail.svelte";
import { ADD_EMAIL } from "./sections";

/** The account's sign-in email, with controls to add, change, or remove it. */
let {
  account,
  edit = false,
}: {
  account: AccountView;
  /** Open the email editor when arriving from a warning. */
  edit?: boolean;
} = $props();

/** The user asked to add or change the email. */
let editingEmail = $state(untrack(() => edit));
const emailChange = $derived(account.email_change);
/** An add or a change of the email under way, which its dialog shows. */
const changingEmail = $derived(
  editingEmail ||
    emailChange?.kind === "sending" ||
    emailChange?.kind === "awaiting_code" ||
    emailChange?.kind === "confirming",
);
const removingEmail = $derived(emailChange?.kind === "removing");
/** The user asked to remove the email, which its dialog confirms. */
let confirmingRemoval = $state(false);

let emailActions = $state<HTMLElement>();
let finishingEmail = false;

// An add, a change or a removal of the email, once done, can take away the
// button that had focus, so focus goes to the row's first button: "Change",
// or "Add" after a removal. Nothing outside a modal dialog takes focus, so
// it waits for the dialog to close.
$effect(() => {
  const was = finishingEmail;
  finishingEmail =
    emailChange?.kind === "confirming" || emailChange?.kind === "removing";
  if (!was || emailChange) return;
  tick().then(() => emailActions?.querySelector("button")?.focus());
});
</script>

<div class="line email">
  <div class="line-head">
    <p class={["value", !account.email && "muted"]}>
      {account.email ?? "None"}
    </p>
    <div class="line-actions" bind:this={emailActions}>
      {#if account.email}
        <button
          type="button"
          class="secondary sm"
          aria-label="Change email"
          disabled={removingEmail}
          onclick={() => (editingEmail = true)}
        >
          Change
        </button>
        <!-- Busy, not disabled, so focus stays on it while it
          works. -->
        <button
          type="button"
          class="ghost sm end"
          aria-label="Remove email"
          aria-disabled={removingEmail}
          onclick={() => (confirmingRemoval = true)}
        >
          {#if removingEmail}<Spinner size={12} />{/if}
          Remove
        </button>
      {:else}
        <button
          type="button"
          class="secondary sm"
          id={ADD_EMAIL}
          aria-label="Add email"
          onclick={() => (editingEmail = true)}
        >
          Add
        </button>
      {/if}
    </div>
  </div>
  <p class="hint">
    An email lets you sign in with your password and a code from your inbox.
    We also send security notices and, on request, a link to reset your
    account and clear your chats.
  </p>
  {#if account.email_refused}
    <p class="refused">
      <Icon name="alert" size={14} />
      Mail to this address isn't getting through. Change the
      address, or notices and a reset link won't reach you.
    </p>
  {/if}
</div>

{#if changingEmail}
  <EmailDialog {account} onclose={() => (editingEmail = false)} />
{/if}
{#if confirmingRemoval}
  <RemoveEmail {account} onclose={() => (confirmingRemoval = false)} />
{/if}

<style>
  .line {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .line-head {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
    align-items: center;
  }

  .value {
    flex: 1 1 auto;
    min-width: 0;
    color: var(--text-strong);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  .value.muted {
    color: var(--text-muted);
  }

  .line-actions {
    display: flex;
    gap: var(--space-2);
  }

  .hint {
    text-wrap: pretty;
  }

  .refused {
    display: flex;
    gap: var(--space-1);
    align-items: flex-start;
    color: var(--warn-text);
    font-size: var(--fs-xs);
  }

  .refused > :global(svg) {
    flex: none;
    margin-top: 0.1rem;
  }
</style>
