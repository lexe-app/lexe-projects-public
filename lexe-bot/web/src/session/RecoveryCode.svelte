<script lang="ts">
import { dispatch } from "../lib/views.svelte";
import AccountNumber from "../ui/AccountNumber.svelte";
import { bareAccountNumber } from "../ui/accountNumber";
import { copyWithToast } from "../ui/clipboard";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * The new account's recovery code, shown this once: copy it, or download it
 * with what to sign in with, then say it is saved to go on. An account with
 * an email signs in with it, so the code shows alone; one without signs in
 * with its number, which shows with it. A replacement's new code shows the
 * same way, as `replacing` says.
 */
let {
  account,
  code,
  email,
  hasEmail = false,
  password = "",
  replacing = null,
  titleId,
}: {
  /** The account number, as `1234 567 894`. */
  account: string;
  code: string;
  email: string | null;
  /**
   * That the account has an email, which `email` may not name yet: a reset
   * account's comes with its first read.
   */
  hasEmail?: boolean;
  /** The password just chosen, if this page has it, for password managers. */
  password?: string;
  /**
   * The code replaces the account's, which works until lexe.bot takes this
   * one: whether it is being sent, why the last send failed, whether
   * lexe.bot may have taken it, and what Cancel, which drops it, does.
   */
  replacing?: {
    sending: boolean;
    error: string | null;
    maybeTaken: boolean;
    oncancel: () => void;
  } | null;
  /** The heading's id, for a dialog that it names. */
  titleId?: string;
} = $props();

let saved = $state(false);
const number = $derived(bareAccountNumber(account));

/** What Download saves, a paragraph to a line. */
const text = $derived(
  [
    "lexe.bot recovery code",
    "",
    ...(email
      ? [
          `Recovery code: ${code}`,
          "",
          "This code lets you back into your account if you forget your " +
            "password. Anyone who has the code can read your chats. Keep " +
            "the code somewhere safe, such as a password manager. If you " +
            "lose the code, or someone else may have seen the code, make a " +
            "new code in Settings.",
          "",
          `You sign in with ${email} and your password, or with your ` +
            `account number, ${number}.`,
        ]
      : [
          `Account number: ${number}`,
          `Recovery code:  ${code}`,
          "",
          "You sign in with your account number and your password. The " +
            "recovery code lets you back in if you forget your password. " +
            "Anyone who has the code can read your chats. Keep the number " +
            "and the code somewhere safe, such as a password manager. If " +
            "you lose the code, or someone else may have seen the code, " +
            "make a new code in Settings.",
        ]),
    "",
  ].join("\n"),
);

function download() {
  const url = URL.createObjectURL(new Blob([text], { type: "text/plain" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = `lexe-bot-recovery-code-${number}.txt`;
  link.click();
  URL.revokeObjectURL(url);
}

function done(e: SubmitEvent) {
  e.preventDefault();
  if (replacing?.sending) return;
  dispatch({ kind: "recovery_code_saved" });
}
</script>

<div class="recovery">
  {#if replacing}
    <h1 id={titleId}>Save your new recovery code</h1>
    <p class="lead">
      Once you continue, the new code replaces your old code, which then stops
      working. If you forget your password, this code is the only way back to
      your chats and files.
    </p>
  {:else}
    <h1 id={titleId}>Save your recovery code</h1>
    <p class="lead">
      If you forget your password, this code is the only way back to your chats
      and files. Without the code, an account with an email can only be reset
      to empty. You won't see the code again.
    </p>
  {/if}
  {#if !email && !hasEmail}
    <p class="lead">You sign in with your account number and your password.</p>
  {/if}

  <dl>
    {#if !email}
      <dt>Account number</dt>
      <dd class="account mono"><AccountNumber number={account} /></dd>
    {/if}
    <dt>Recovery code</dt>
    <dd class="code mono">{code}</dd>
  </dl>

  <div class="buttons">
    <button
      type="button"
      class="secondary"
      onclick={() => copyWithToast(code, "Copied your recovery code")}
    >
      <Icon name="copy" size={16} /> Copy
    </button>
    <button type="button" class="secondary" onclick={download}>
      <Icon name="download" size={16} /> Download
    </button>
  </div>

  <form class="done" onsubmit={done}>
    <!-- An account without an email signs in with its number, which was
      unknown as its password was chosen. So password managers get the two
      here, as this is sent. -->
    {#if !email && password}
      <input
        type="text"
        autocomplete="username"
        value={number}
        hidden
        readonly
      />
      <input
        type="password"
        autocomplete="new-password"
        value={password}
        hidden
        readonly
      />
    {/if}
    {#if replacing?.error}
      <div class="callout bad" role="alert">
        <Icon name="alert" size={16} />
        <p>{replacing.error}</p>
      </div>
    {/if}
    <label class="check">
      <input type="checkbox" bind:checked={saved} />
      {replacing
        ? "I saved my new recovery code somewhere safe"
        : "I saved my recovery code somewhere safe"}
    </label>
    {#if replacing}
      <div class="buttons">
        <button
          type="button"
          class="ghost"
          disabled={replacing.sending}
          onclick={replacing.oncancel}
        >
          {replacing.maybeTaken ? "Close" : "Cancel"}
        </button>
        <!-- Busy, not disabled, so that focus stays on it while it sends. -->
        <button
          type="submit"
          aria-disabled={replacing.sending}
          disabled={!saved}
        >
          {#if replacing.sending}
            <Spinner size={14} /> Saving…
          {:else}
            {replacing.error ? "Try again" : "Continue"}
          {/if}
        </button>
      </div>
    {:else}
      <button type="submit" class="wide" disabled={!saved}>Continue</button>
    {/if}
  </form>
</div>

<style>
  .recovery,
  .done {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  h1 {
    font-size: var(--fs-xl);
  }

  .lead {
    margin-top: calc(-1 * var(--space-3));
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  dl {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin: 0;
    padding: var(--space-4);
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  dt {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
  }

  dd {
    margin: 0 0 var(--space-2);
    color: var(--text-strong);
  }

  dd:last-child {
    margin-bottom: 0;
  }

  .code {
    font-size: 1rem;
    line-height: 1.7;
    letter-spacing: 0.04em;
    word-spacing: 0.2em;
  }

  .buttons {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--space-2);
  }
</style>
