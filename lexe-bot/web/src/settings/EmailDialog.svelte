<script lang="ts">
import { flushSync, onMount, untrack } from "svelte";
import type { AccountView, EmailChange } from "../../wasm/lexe_bot_wasm.js";
import { announce, withdraw } from "../lib/announce.svelte";
import { dispatch } from "../lib/views.svelte";
import CodeField, { RESENT } from "../session/CodeField.svelte";
import FakeMail from "../session/FakeMail.svelte";
import { takeCodes } from "../session/mailedCode";
import { signInName } from "../ui/accountNumber";
import Icon from "../ui/Icon.svelte";
import PasswordField from "../ui/PasswordField.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * A modal dialog that adds the account's email or changes it: the address,
 * which the core mails a code, then that code with the password, which
 * leaves its field as it goes. Asking for a new code says one is on its way,
 * in place of the last refusal, until the next code sent or refusal. While
 * the core sends or confirms, the dialog stays, its fields and buttons off,
 * and it closes once the code is taken. Closing it, by Cancel, Escape or a
 * click outside too, sends `cancel_email_change`, which ends a change still
 * under way, and calls `onclose`.
 */
let { account, onclose }: { account: AccountView; onclose: () => void } =
  $props();

const id = $props.id();
let dialog: HTMLDialogElement;
let email = $state("");
let code = $state("");
let password = $state("");
const change = $derived(account.email_change);
const busy = $derived(
  change?.kind === "sending" || change?.kind === "confirming",
);

/** When the address was last sent, in ms: its code is mailed after. */
let sentAt = 0;
let held: Extract<EmailChange, { kind: "awaiting_code" }> | null = null;
/**
 * The code awaited, with where it went, held while the core confirms it, as
 * that view names no address. Null until a code is sent.
 */
const sent = $derived.by(() => {
  if (change?.kind !== "confirming") {
    held = change?.kind === "awaiting_code" ? change : null;
  }
  return held;
});
/** Why the core refused the last address, code or password. */
const refusal = $derived(
  change?.kind === "refused" || change?.kind === "awaiting_code"
    ? change.error
    : null,
);

/** A new code was asked for, since the last code sent or refusal. */
let resent = $state(false);
/** New codes asked for, each of which starts the mail box over. */
let resends = $state(0);

// A refusal, such as of one code too many, says none is on its way.
$effect.pre(() => {
  if (refusal) resent = false;
});

// The live region says a new code is on its way only while the note does.
$effect(() => {
  if (resent) return () => withdraw(RESENT);
});

/** The last refusal, unless a new code was asked for since. */
const error = $derived(resent ? null : refusal);
const emailError = $derived(error?.kind === "email" ? error.message : "");
const codeError = $derived(error?.kind === "bad_code" ? error.message : "");
const passwordError = $derived(
  error?.kind === "bad_login" ? error.message : "",
);
const formError = $derived(
  error && !emailError && !codeError && !passwordError ? error.message : "",
);

onMount(() => dialog.showModal());

// A refusal puts the cursor back in the field it's about.
$effect(() => {
  if (!error) return;
  const field = dialog.querySelector<HTMLElement>("[aria-invalid=true]");
  (field ?? dialog.querySelector<HTMLElement>("input"))?.focus();
});

// A code that a mail's link hands over fills the field, and the cursor goes
// to the password, which confirming it takes too.
const awaitingCode = $derived(sent !== null && !busy);
$effect(() => {
  if (!awaitingCode) return;
  return takeCodes(sentAt, (taken) =>
    untrack(() => {
      code = taken;
      flushSync();
      dialog.querySelector<HTMLElement>("[autocomplete$=password]")?.focus();
    }),
  );
});

// Once the core has taken the code, the change is done.
let confirming = false;
$effect(() => {
  const was = confirming;
  confirming = change?.kind === "confirming";
  if (was && !change) dialog.close();
});

function submit(e: SubmitEvent) {
  e.preventDefault();
  if (busy) return;
  if (sent === null) {
    sentAt = Date.now();
    dispatch({ kind: "set_email", email: email.trim() });
    return;
  }
  const typed = password;
  if (!typed) return;
  password = "";
  resent = false;
  flushSync();
  dispatch({ kind: "confirm_email", code, password: typed });
}

function resend() {
  code = "";
  resent = true;
  resends++;
  dispatch({ kind: "resend_email_code" });
  announce(RESENT);
}

/** Closes on a click on the backdrop, which targets the dialog itself. */
function closeOnBackdrop(e: MouseEvent) {
  if (e.target === dialog && !busy) dialog.close();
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
  onclick={closeOnBackdrop}
  oncancel={(e) => busy && e.preventDefault()}
  onclose={leave}
>
  <form class="panel" onsubmit={submit} novalidate>
    <h2 id="{id}-title">
      {account.email ? "Change your email" : "Add an email"}
    </h2>

    {#if formError}
      <div class="callout bad" role="alert">
        <Icon name="alert" size={16} />
        <p>{formError}</p>
      </div>
    {/if}

    {#if sent === null}
      <div class="field">
        <label for="{id}-email">Email</label>
        <input
          id="{id}-email"
          type="email"
          autocomplete="email"
          disabled={busy}
          aria-invalid={!!emailError}
          aria-describedby={emailError ? `${id}-email-error` : undefined}
          {@attach (input) => input.focus()}
          bind:value={email}
        />
        {#if emailError}
          <p class="error-text" id="{id}-email-error">{emailError}</p>
        {/if}
      </div>
    {:else}
      <p>
        Enter the code we sent to <strong>{sent.email}</strong>. The code
        works for 10 minutes.
      </p>
      <CodeField
        error={codeError}
        notice={resent ? RESENT : ""}
        disabled={busy}
        bind:value={code}
      />
      {#if sent.mail_kept}
        {#key resends}<FakeMail email={sent.email} />{/key}
      {/if}
      <button type="button" class="link resend" disabled={busy} onclick={resend}>
        Send a new code
      </button>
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
        error={passwordError}
        disabled={busy}
        bind:value={password}
      />
    {/if}

    <div class="buttons">
      <button
        type="button"
        class="ghost"
        disabled={busy}
        onclick={() => dialog.close()}
      >
        Cancel
      </button>
      <!-- Busy, not disabled, so that focus stays on it while it works. -->
      <button
        type="submit"
        aria-disabled={busy}
        disabled={sent !== null && !busy && !password}
      >
        {#if busy}<Spinner size={14} />{/if}
        {sent === null
          ? "Send code"
          : account.email
            ? "Change email"
            : "Add email"}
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
    overflow-wrap: anywhere;
  }

  strong {
    font-weight: var(--fw-label);
  }

  .resend {
    align-self: flex-start;
    font-size: var(--fs-sm);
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
