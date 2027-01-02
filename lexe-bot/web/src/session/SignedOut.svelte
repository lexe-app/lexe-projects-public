<script lang="ts">
import { tick, untrack } from "svelte";
import type {
  ErrorKind,
  ErrorView,
  SessionView,
  SignupPolicy,
} from "../../wasm/lexe_bot_wasm.js";
import { PRIVACY_POLICY, TERMS } from "../connections/connections";
import { STAGING_BUILDS } from "../lib/apps";
import { checkPassword, clientKind } from "../lib/client";
import { navigate } from "../lib/router.svelte";
import { connected, dispatch } from "../lib/views.svelte";
import { takeToken } from "../reset/token";
import { bareAccountNumber } from "../ui/accountNumber";
import { copyWithToast } from "../ui/clipboard";
import Icon from "../ui/Icon.svelte";
import MacApp from "../ui/MacApp.svelte";
import PasswordField from "../ui/PasswordField.svelte";
import { focusError, refocusAfterWork } from "../ui/refocus.svelte";
import AuthLayout from "./AuthLayout.svelte";
import CodeForm from "./CodeForm.svelte";
import { gateInvite } from "./gate";
import KeepUnlocked from "./KeepUnlocked.svelte";
import Progress from "./Progress.svelte";
import RecoveryCode from "./RecoveryCode.svelte";

type AwaitingCode = Extract<SessionView, { kind: "awaiting_code" }>;

/**
 * Signing up, with an email or without, signing in and recovering with the
 * recovery code, one form each, and what follows one: its steps while the
 * core works on it, the code that it mailed, and a new account's recovery
 * code. Those show in the form's place, and the form stays, with what was
 * typed, for a second try. Where sign-up needs an invite, a choice between
 * having one and joining the waiting list comes before its form.
 */
let {
  page,
  notice = null,
  gone = null,
  error,
  unfinished,
  working,
  awaiting = null,
  recovery = null,
  elsewhere = false,
  keepUnlocked = null,
}: {
  page: "sign_up" | "sign_in" | "recover";
  /** Why the user is asked to sign in, if for something under way. */
  notice?: string | null;
  /**
   * That the account was deleted or reset, which shows on the first form,
   * not on those the user moves to.
   */
  gone?: string | null;
  /** Why the last attempt failed. */
  error: ErrorView | null;
  /** An earlier sign-up may have gone through, its answer lost. */
  unfinished: boolean;
  /** The task under way, if any. */
  working: Extract<SessionView, { kind: "working" }> | null;
  /** The mailed code the session awaits, if it does. */
  awaiting?: AwaitingCode | null;
  /** The new account's recovery code, once signed up. */
  recovery?: Extract<SessionView, { kind: "recovery_code" }> | null;
  /**
   * Another tab has the device's account, or this one is taking it. A form
   * sent here then takes it first.
   */
  elsewhere?: boolean;
  /**
   * This browser's choice to keep the account unlocked, if it has one, which
   * the sign-in form shows; signing up and recovering follow it.
   */
  keepUnlocked?: boolean | null;
} = $props();

/** The forms: signing up has one with an email, and one without. */
type Form = "sign_up" | "no_email" | "sign_in" | "recover";

const TEXT: Record<Form, { title: string; submit: string }> = {
  sign_up: { title: "Create your account", submit: "Continue" },
  no_email: { title: "Create your account", submit: "Create account" },
  sign_in: { title: "Sign in", submit: "Sign in" },
  recover: { title: "Recover your account", submit: "Recover account" },
};
/** The errors that go by a field; the rest go on the form. */
const FIELD_ERRORS: ErrorKind[] = [
  "email",
  "password",
  "account_number",
  "recovery_code",
  "invite",
];

const id = $props.id();
/** The sign-in's email or account number. */
let name = $state("");
let password = $state("");
let confirm = $state("");
let email = $state("");
let recoveryCode = $state("");
let invite = $state("");
/** The sign-in's choice to keep the account unlocked, sent with it. */
let keep = $derived(keepUnlocked ?? false);
/** The sign-up with an email shows, not the one without. */
let withEmail = $state(true);
/** The form sent last, which the core's error is about. */
let sent = $state<Form>();
/** Set once a form is sent, so that its own checks show. */
let checked = $state(false);
/** A form sent while another tab had the account, to send once it's here. */
let waiting = $state(false);
/** Set once the user moves to another form. */
let moved = $state(false);
/** Set as the user leaves the code screen, to type the address again. */
let retype = $state(false);
/** On staging, the invite its gate gives this person, once asked. */
let gate = $state<string | null>();
/**
 * Whether sign-up needs an invite, once lexe.bot says. Until then, or if it
 * can't, the sign-up shows as it did before lexe.bot could say.
 */
let policy = $state<SignupPolicy | null>(null);
/** The user has an invite: they said so, or its link opened the page. */
let hasInvite = $state(false);
let form = $state<HTMLFormElement>();

/** The error that showed as the form was sent, until the core answers. */
let sentOver: ErrorView | null | undefined;

let held: AwaitingCode | null = null;
/**
 * The mailed code the session awaits, held through the work that entering
 * it starts, so that its screen stays until the session goes on.
 */
const mailed = $derived.by(() => {
  held = awaiting ?? (working ? held : null);
  return held;
});
/** What follows the form shows in its place. */
const hidden = $derived(!!(working || mailed || recovery));
refocusAfterWork(() => hidden, () => form);

// The core refuses some forms with no work to hide them, as one with a
// mistyped account number.
$effect(() => {
  if (error === sentOver || sentOver === undefined || hidden) return;
  sentOver = undefined;
  focusError(form);
});

const shownForm = $derived<Form>(
  page === "sign_up" && !withEmail ? "no_email" : page,
);
const shown = $derived(sent === shownForm ? error : null);
/**
 * That the account is gone, as a notice. It shows when this form's own
 * attempt found it deleted, and otherwise until the user moves to another
 * form.
 */
const goneNotice = $derived(
  shown?.kind === "account_deleted" ? shown.message : moved ? null : gone,
);
// That the account was deleted is a notice, not a failure.
const formError = $derived(
  shown &&
    shown.kind !== "account_deleted" &&
    !FIELD_ERRORS.includes(shown.kind)
    ? shown.message
    : "",
);
const nameError = $derived(errorFor("account_number"));
const emailError = $derived(errorFor("email"));
const recoveryCodeError = $derived(errorFor("recovery_code"));
const inviteError = $derived(errorFor("invite"));
/** Sign-up needs an invite that staging's gate, if any, didn't give. */
const inviteOnly = $derived(
  policy === "invite_only" && (clientKind !== "staging" || gate === null),
);
/** In the sign-up's place, the choice of an invite or the waiting list. */
const choosing = $derived(
  page === "sign_up" && inviteOnly && !hasInvite && !unfinished,
);
/**
 * The invite's field shows where sign-up needs one, or the user has one.
 * Staging's gate gives it, unless it gave none. Where the policy is
 * unknown, a sign-up refused for want of one asks for it.
 */
const askInvite = $derived(
  inviteOnly ||
    hasInvite ||
    (clientKind === "staging" && gate === null) ||
    !!inviteError,
);
/** The core's verdict on a new password, as it is typed. */
const verdict = $derived(
  page === "sign_in"
    ? undefined
    : checkPassword(
        password,
        shownForm === "sign_up" ? email.trim() || null : null,
      ),
);
const mismatch = $derived(
  checked && page !== "sign_in" && confirm !== password
    ? "The passwords don't match."
    : "",
);

/** The core's error, if it is about field `kind`. */
function errorFor(kind: ErrorKind): string {
  return shown?.kind === kind ? shown.message : "";
}

/** Moves to another form, whose own checks show once it's sent. */
function leave() {
  checked = false;
  moved = true;
}

function go(to: string) {
  leave();
  navigate(to);
}

function switchEmail() {
  leave();
  withEmail = !withEmail;
}

/** The core's last error said the account was deleted. */
let foundDeleted = false;

// What was typed was for an account that is gone, so once the core finds
// it deleted, the forms empty, as they start after a sign-out. A later
// update with the same error leaves what was typed since.
$effect.pre(() => {
  const deleted = error?.kind === "account_deleted";
  if (deleted && !foundDeleted) {
    name = password = confirm = email = recoveryCode = invite = "";
    checked = false;
  }
  foundDeleted = deleted;
});

// What follows a mailed code is about the form that mailed it. That form
// gets the address, in case this page opened on the code.
$effect.pre(() => {
  if (!awaiting) return;
  const { task, email: to } = awaiting;
  sent = task;
  untrack(() => {
    if (task === "sign_in") name ||= to;
    else {
      withEmail = true;
      email ||= to;
      hasInvite = true;
    }
  });
});

/** Leaves the code screen for the form that mailed the code. */
function cancelCode() {
  retype = true;
  dispatch({ kind: "cancel_code" });
}

// Back from the code screen, the cursor goes to the address.
$effect(() => {
  if (!retype || hidden) return;
  retype = false;
  form?.querySelector<HTMLElement>("[autocomplete=username]")?.focus();
});

// On staging, the gate's invite, asked for as the sign-up shows.
$effect(() => {
  if (clientKind === "staging" && page === "sign_up" && gate === undefined) {
    askGate();
  }
});

/** Staging's invite for this person, asked again if the gate gave none. */
async function askGate(): Promise<string | null> {
  gate ??= await gateInvite();
  return gate;
}

askPolicy();

/** Asks lexe.bot whether sign-up needs an invite. */
async function askPolicy() {
  try {
    policy = await (await connected()).signupPolicy();
  } catch {
    // Unknown, so the sign-up shows its form, as before lexe.bot could say.
  }
}

// An invite's mailed link opens the sign-up with its code in the fragment.
$effect.pre(() => {
  if (page === "sign_up") takeInvite();
});

/** Fills the invite field from the address's fragment, if it has one. */
function takeInvite() {
  if (!location.hash) return;
  invite = takeToken() ?? "";
  hasInvite = true;
}

/** The user has an invite, so the sign-up's form shows, focused. */
async function haveInvite() {
  hasInvite = true;
  await tick();
  form?.querySelector<HTMLElement>("input")?.focus();
}

// Once this tab has the account, send the form that waited for it.
$effect(() => {
  if (!waiting || elsewhere) return;
  waiting = false;
  send();
});

async function submit(e: SubmitEvent) {
  e.preventDefault();
  checked = true;
  if (page !== "sign_in" && confirm !== password) {
    await tick();
    focusError(form);
    return;
  }
  sent = shownForm;
  if (!elsewhere) return send();
  waiting = true;
  dispatch({ kind: "use_here" });
}

/**
 * Sends the shown form to the core. On staging, a sign-up with no invite
 * typed takes the gate's.
 */
async function send() {
  sentOver = error;
  // The same refusal again is no change, so go to its reason now.
  if (shown) focusError(form);
  if (page === "sign_in") {
    // Password managers save the name as sent, so send a number bare.
    if (/^[\d\s]+$/.test(name)) name = bareAccountNumber(name);
    if (keepUnlocked !== null && keep !== keepUnlocked) {
      dispatch({ kind: "keep_unlocked", keep });
    }
    dispatch({ kind: "sign_in", name, password });
  } else if (page === "recover") {
    dispatch({ kind: "recover", code: recoveryCode, password });
  } else {
    const typed = invite.trim() || null;
    dispatch({
      kind: "sign_up",
      password,
      email: withEmail ? email.trim() : null,
      invite: typed ?? (clientKind === "staging" ? await askGate() : null),
    });
  }
}
</script>

{#snippet link(label: string, onclick: () => void)}
  <button type="button" class="link" {onclick}>{label}</button>
{/snippet}

<!-- Prod's offer of the Mac app, on the sign-in and the sign-up. Staging's
  sign-up offers its builds with the invite instead. -->
{#snippet macOffer()}
  {#if clientKind === "prod" && page !== "recover"}
    <div class="app-invite"><MacApp /></div>
  {/if}
{/snippet}

<svelte:window
  onhashchange={() => {
    if (page === "sign_up") takeInvite();
  }}
/>

<AuthLayout>
  {#if recovery}
    <RecoveryCode
      account={recovery.account}
      code={recovery.code}
      email={recovery.email}
      {password}
    />
  {:else if mailed}
    <CodeForm awaiting={mailed} working={!!working} oncancel={cancelCode} />
  {:else if working}
    <Progress {working} />
  {:else if choosing}
    <div class="auth-form">
      {#if goneNotice}
        <p class="gone" role="note">{goneNotice}</p>
      {/if}
      <h1>{TEXT.sign_up.title}</h1>
      <p class="lead">lexe.bot is invite-only for now.</p>
      <button type="button" class="wide" onclick={haveInvite}>
        I have an invite code
      </button>
      <button
        type="button"
        class="wide secondary"
        onclick={() => go("/waitlist")}
      >
        Join the waiting list
      </button>
      <div class="links">
        <p>Have an account? {@render link("Sign in", () => go("/sign-in"))}</p>
      </div>
      {@render macOffer()}
    </div>
  {/if}
  <form
    class="auth-form"
    hidden={hidden || choosing}
    onsubmit={submit}
    novalidate
    bind:this={form}
  >
    {#if goneNotice}
      <p class="gone" role="note">{goneNotice}</p>
    {/if}
    <h1>{TEXT[shownForm].title}</h1>
    {#if notice}<p class="callout" role="note">{notice}</p>{/if}
    {#if shownForm === "sign_up"}
      <p class="lead">
        Your password encrypts everything, so choose a strong password. Nobody
        at lexe.bot can read your password or recover what the password
        encrypts.
      </p>
    {:else if shownForm === "no_email"}
      <p class="lead">
        You don't need an email or phone number. You'll sign in with an
        account number we give you, and your password, which encrypts
        everything.
      </p>
    {:else if shownForm === "recover"}
      <p class="lead">Your recovery code lets you set a new password.</p>
    {/if}

    {#if page === "sign_up" && unfinished}
      <div class="callout warn" role="note">
        <Icon name="alert" size={16} />
        <div class="unfinished">
          <p>
            A sign-up from this device may not have finished. Sign up again
            with the same password to finish the sign-up, or start over.
          </p>
          <button
            type="button"
            class="secondary sm"
            onclick={() => dispatch({ kind: "discard_sign_up" })}
          >
            Start over
          </button>
        </div>
      </div>
    {/if}

    {#if formError}
      <div class="callout bad" role="alert" tabindex="-1">
        <Icon name="alert" size={16} />
        <p>{formError}</p>
      </div>
    {/if}

    {#if shownForm === "sign_up"}
      <div class="field">
        <label for="{id}-email">Email</label>
        <input
          id="{id}-email"
          type="email"
          autocomplete="username"
          aria-invalid={!!emailError}
          aria-describedby="{id}-email-note"
          bind:value={email}
        />
        {#if emailError}
          <p class="error-text" id="{id}-email-note">{emailError}</p>
        {:else}
          <p class="hint" id="{id}-email-note">
            You sign in with this address, and get your receipts there.
          </p>
        {/if}
        <details class="hint lose">
          <summary>What if I lose my password?</summary>
          <p>
            Your recovery code, which you get next, lets you set a new
            password. If you lose the password and the code, a link mailed to
            this address can reset your account. You then keep the account
            number, plan and credits, but lose the chats and files. Anyone who
            can read that mailbox can reset your account too.
          </p>
        </details>
      </div>
    {:else if page === "sign_in"}
      <div class="field">
        <label for="{id}-name">Email or account number</label>
        <input
          id="{id}-name"
          inputmode="email"
          autocomplete="username"
          autocapitalize="none"
          autocorrect="off"
          spellcheck="false"
          aria-invalid={!!nameError}
          aria-describedby={nameError ? `${id}-name-error` : undefined}
          bind:value={name}
        />
        {#if nameError}
          <p class="error-text" id="{id}-name-error">{nameError}</p>
        {/if}
      </div>
    {:else if page === "recover"}
      <div class="field">
        <label for="{id}-code">Recovery code</label>
        <input
          id="{id}-code"
          class="mono"
          autocomplete="off"
          autocapitalize="characters"
          spellcheck="false"
          aria-invalid={!!recoveryCodeError}
          aria-describedby="{id}-code-note"
          bind:value={recoveryCode}
        />
        {#if recoveryCodeError}
          <p class="error-text" id="{id}-code-note">{recoveryCodeError}</p>
        {:else}
          <p class="hint" id="{id}-code-note">
            Spaces, dashes and case don't matter.
          </p>
        {/if}
      </div>
    {/if}

    <PasswordField
      label={page === "recover" ? "New password" : "Password"}
      autocomplete={page === "sign_in" ? "current-password" : "new-password"}
      error={errorFor("password")}
      {verdict}
      hint={page === "sign_in"
        ? ""
        : "Use a long, unusual password, such as a few random words."}
      bind:value={password}
    />

    {#if page === "sign_in" && keepUnlocked !== null}
      <KeepUnlocked bind:keep />
    {/if}

    {#if page !== "sign_in"}
      <PasswordField
        label="Confirm password"
        autocomplete="new-password"
        error={mismatch}
        bind:value={confirm}
      />
    {/if}

    {#if page === "sign_up" && askInvite}
      <div class="field">
        <label for="{id}-invite">Invite code</label>
        <input
          id="{id}-invite"
          class="mono"
          autocomplete="off"
          autocapitalize="none"
          spellcheck="false"
          aria-invalid={!!inviteError}
          aria-describedby="{id}-invite-note"
          bind:value={invite}
        />
        {#if inviteError}
          <p class="error-text" id="{id}-invite-note">{inviteError}</p>
        {:else}
          <p class="hint" id="{id}-invite-note">
            lexe.bot is invite-only for now.
          </p>
        {/if}
      </div>
    {/if}

    <button type="submit" class="wide">{TEXT[shownForm].submit}</button>
    {#if page === "sign_up"}
      <p class="hint agreement">
        By creating an account you agree to the
        <a href={TERMS} target="_blank" rel="noreferrer">Terms</a>
        and the
        <a href={PRIVACY_POLICY} target="_blank" rel="noreferrer">
          Privacy Policy
        </a>.
      </p>
    {/if}

    <div class="links">
      {#if page === "sign_up"}
        <p>
          {@render link(
            withEmail ? "Sign up without an email" : "Sign up with an email",
            switchEmail,
          )}
        </p>
        <p>Have an account? {@render link("Sign in", () => go("/sign-in"))}</p>
        {#if inviteOnly}
          <p>
            No invite?
            {@render link("Join the waiting list", () => go("/waitlist"))}
          </p>
        {/if}
      {:else if page === "sign_in"}
        <p>
          New here? {@render link("Create an account", () => go("/sign-up"))}
        </p>
        <p>
          Forgot your password?
          {@render link("Use your recovery code", () => go("/recover"))}
        </p>
      {:else}
        <p>
          Remember your password after all?
          {@render link("Sign in", () => go("/sign-in"))}
        </p>
        <p>
          Lost the recovery code too?
          {@render link("Reset by email", () => go("/recover/email"))}
        </p>
      {/if}
    </div>

    {#if page === "sign_up" && gate}
      {@const code = gate}
      <div class="app-invite">
        <p>
          Get the app for Android or a Mac with Apple silicon from
          <a href={STAGING_BUILDS} target="_blank" rel="noopener">
            lexe.bot staging
          </a>
          on GitHub.
        </p>
        <p>
          Signing up in the desktop or mobile app? Your invite code is
          <span class="mono">{code}</span>
          <button
            type="button"
            class="ghost icon sm"
            aria-label="Copy your invite code"
            onclick={() => copyWithToast(code, "Copied your invite code")}
          >
            <Icon name="copy" size={14} />
          </button>
        </p>
      </div>
    {/if}
    {@render macOffer()}
  </form>
</AuthLayout>

<style>
  .auth-form {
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

  .gone {
    color: var(--text-strong);
  }

  .lose summary {
    width: fit-content;
    cursor: pointer;
  }

  .lose p {
    margin-top: var(--space-1);
  }

  .unfinished {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    align-items: flex-start;
  }

  .agreement {
    margin-top: calc(-1 * var(--space-3));
    text-align: center;
  }

  .links {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-align: center;
  }

  .app-invite {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-top: var(--space-4);
    border-top: 1px solid var(--border);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-align: center;
  }

  .app-invite .mono {
    color: var(--text-strong);
  }

  .app-invite button {
    vertical-align: middle;
  }
</style>
