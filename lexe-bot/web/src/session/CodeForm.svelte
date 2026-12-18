<script lang="ts">
import { flushSync, untrack } from "svelte";
import type { ErrorKind, SessionView } from "../../wasm/lexe_bot_wasm.js";
import { announce, withdraw } from "../lib/announce.svelte";
import { checkPassword } from "../lib/client";
import { dispatch } from "../lib/views.svelte";
import Icon from "../ui/Icon.svelte";
import PasswordField from "../ui/PasswordField.svelte";
import Spinner from "../ui/Spinner.svelte";
import CodeField, { RESENT } from "./CodeField.svelte";
import FakeMail from "./FakeMail.svelte";
import { takeCodes } from "./mailedCode";

/**
 * The code that a sign-up or a sign-in by email mailed, entered to go on.
 * While the core takes it, the form stays with its field and links off. A
 * wrong code says so under the field and puts the cursor back in it.
 * Asking for a new code clears the field and says one is on its way, in
 * place of the last refusal, until the next entry or refusal. Leaving calls
 * `oncancel`, which goes back to the form that mailed it. A step taken up
 * again after a reload asks for the password with the code, as the form
 * that mailed it did, and a sign-in's asks for it for a new code too.
 */
let {
  awaiting,
  working,
  oncancel,
}: {
  awaiting: Extract<SessionView, { kind: "awaiting_code" }>;
  /** The code entered is being taken. */
  working: boolean;
  oncancel: () => void;
} = $props();

/** The core's errors that a password asked again shows by its field. */
const PASSWORD_ERRORS: ErrorKind[] = ["password", "bad_login"];

let code = $state("");
let password = $state("");
let confirm = $state("");
let form: HTMLFormElement;
const signUp = $derived(awaiting.task === "sign_up");
const asksPassword = $derived(awaiting.password_needed);
/** The months of the plan that a sign-up's invite comps. */
const months = $derived(awaiting.invite_months);
/** Why the last code was refused, once the core has answered. */
const error = $derived(working ? null : awaiting.error);

/** A new code was asked for, since the last entry or refusal. */
let resent = $state(false);
/** New codes asked for, each of which starts the mail box over. */
let resends = $state(0);
/**
 * What a step taken up again was last held back from for want of its
 * password, until it goes: its fields then say what they lack.
 */
let checked = $state<"enter" | "resend" | null>(null);

// A refusal, such as of one code too many, says none is on its way.
$effect.pre(() => {
  if (error) resent = false;
});

// The live region says a new code is on its way only while the note does.
$effect(() => {
  if (resent) return () => withdraw(RESENT);
});

/** The last refusal, unless a new code was asked for since. */
const shown = $derived(resent ? null : error);
const codeError = $derived(shown?.kind === "bad_code" ? shown.message : "");
const noPassword = $derived(
  !checked || password
    ? ""
    : checked === "enter"
      ? "Enter your password."
      : "Enter your password to get a new code.",
);
const mismatch = $derived(
  checked === "enter" && signUp && confirm !== password
    ? "The passwords don't match."
    : "",
);
const passwordError = $derived(
  noPassword ||
    (asksPassword && shown && PASSWORD_ERRORS.includes(shown.kind)
      ? shown.message
      : ""),
);
const formError = $derived(
  shown && !codeError && !passwordError ? shown.message : "",
);
/** The core's verdict on a sign-up's password, as it is typed. */
const verdict = $derived(
  asksPassword && signUp ? checkPassword(password, awaiting.email) : undefined,
);

// The core's refusal puts the cursor back in the field it's about, its
// text selected, so that the next replaces it.
$effect(() => {
  if (!codeError && !(passwordError && !noPassword)) return;
  const field = form.querySelector<HTMLInputElement>("[aria-invalid=true]");
  field?.focus();
  field?.select();
});

// A code that a mail's link hands over fills the field, and goes as the
// button sends it, unless the password is still to be typed.
$effect(() => {
  if (working) return;
  return takeCodes(awaiting.mailed_at, (taken) => untrack(() => fill(taken)));
});

function fill(taken: string) {
  code = taken;
  flushSync();
  const fields = form.querySelectorAll<HTMLInputElement>(
    "[autocomplete$=password]",
  );
  const empty = [...fields].find((field) => !field.value);
  if (empty) empty.focus();
  else form.requestSubmit();
}

/**
 * Whether a step taken up again lacks the password to `go`: if so, the
 * password's fields say what they lack, and the first takes the cursor.
 */
function lacks(go: "enter" | "resend"): boolean {
  if (!asksPassword) return false;
  checked = go;
  if (!noPassword && !mismatch) return false;
  flushSync();
  form
    .querySelector<HTMLElement>("[autocomplete$=password][aria-invalid=true]")
    ?.focus();
  return true;
}

/**
 * The password typed for a step that asks for it, which its fields then
 * drop: the core holds it from here.
 */
function takePassword(): string | null {
  if (!asksPassword) return null;
  const typed = password;
  password = confirm = "";
  checked = null;
  return typed;
}

function resend() {
  // lexe.bot mails a sign-in another code only for its password.
  if (!signUp && lacks("resend")) return;
  code = "";
  resent = true;
  resends++;
  dispatch({ kind: "resend_code", password: signUp ? null : takePassword() });
  announce(RESENT);
}

function enter(e: SubmitEvent) {
  e.preventDefault();
  if (working || lacks("enter")) return;
  resent = false;
  dispatch({ kind: "enter_code", code, password: takePassword() });
}
</script>

<form class="code-form" onsubmit={enter} novalidate bind:this={form}>
  <h1>Check your email</h1>
  <p class="lead">
    Enter the {signUp ? "" : "sign-in "}code we sent to
    <strong>{awaiting.email}</strong>. The code works for 10 minutes.
  </p>
  {#if asksPassword}
    <p class="lead">This page reloaded, so enter your password again too.</p>
  {/if}

  {#if formError}
    <div class="callout bad" role="alert">
      <Icon name="alert" size={16} />
      <p>{formError}</p>
    </div>
  {/if}

  <CodeField
    error={codeError}
    notice={resent ? RESENT : ""}
    disabled={working}
    bind:value={code}
  />
  {#if months}
    <p class="hint">
      This invite includes your first {months === 1 ? "month" : `${months} months`}
      free.
    </p>
  {/if}

  {#if awaiting.mail_kept}
    {#key resends}
      <FakeMail email={awaiting.email} />
    {/key}
  {/if}

  {#if asksPassword}
    <!-- For password managers, which file a password by its account. -->
    <input
      type="text"
      autocomplete="username"
      value={awaiting.email}
      hidden
      readonly
    />
    <PasswordField
      label="Password"
      autocomplete={signUp ? "new-password" : "current-password"}
      error={passwordError}
      {verdict}
      disabled={working}
      bind:value={password}
    />
    {#if signUp}
      <PasswordField
        label="Confirm password"
        autocomplete="new-password"
        error={mismatch}
        disabled={working}
        bind:value={confirm}
      />
    {/if}
  {/if}

  <!-- Busy, not disabled, so that focus stays on it while it works. -->
  <button type="submit" class="wide" aria-disabled={working}>
    {#if working}<Spinner size={14} />{/if}
    {signUp ? "Create account" : "Sign in"}
  </button>

  <div class="links">
    <button type="button" class="link" disabled={working} onclick={resend}>
      Send a new code
    </button>
    <button type="button" class="link" disabled={working} onclick={oncancel}>
      {signUp ? "Use another email" : "Back"}
    </button>
  </div>
  {#if !signUp}
    <p class="hint">Signing in with your account number takes no code.</p>
  {/if}
</form>

<style>
  .code-form {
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
    overflow-wrap: anywhere;
  }

  .lead strong {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .links {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-6);
    justify-content: center;
    font-size: var(--fs-sm);
  }

  .code-form > .hint {
    margin-top: calc(-1 * var(--space-3));
    text-align: center;
  }
</style>
