<script lang="ts">
import { errorMessage } from "../../lib/api";
import { grouped } from "../../lib/format";
import { keptInvite } from "../../lib/invite";
import {
  deriveUserKey,
  loadRootSecret,
  newRootSecret,
  parseRootSecret,
} from "../../lib/keys";
import { navigate } from "../../lib/router.svelte";
import Secret from "../../lib/Secret.svelte";
import { session, signIn, signUp } from "../../lib/session.svelte";
import { site } from "../../lib/site.svelte";

/**
 * Signup, which shows a new root secret for the user to save, then goes to
 * the desktop, or sign-in with a saved one. A root secret with no account,
 * whether this device held it (say, after staging was rebuilt) or the user
 * just pasted it, is an orphan: the user makes its account, or uses another.
 * While sign-up isn't open, no new root secret is shown, as the server
 * would refuse its account, unless the tab keeps an invite; only a root
 * secret it admits, or an invite, makes one.
 */

type Step =
  | { kind: "save" }
  | { kind: "restore" }
  | { kind: "orphan"; rootSecret: Uint8Array };

/** A new account's root secret, made once, so going back shows it again. */
const newSecret = newRootSecret();
/**
 * Whether a new root secret may sign up: sign-up is open, or the tab keeps
 * an invite.
 */
const admitsNew = $derived(site.signupOpen || keptInvite() !== null);
const stored = session.key ? loadRootSecret() : null;
let step = $state<Step>(
  stored ? { kind: "orphan", rootSecret: stored } : { kind: "save" },
);
let email = $state("");
let pasted = $state("");
let busy = $state(false);
let error = $state("");

async function run(action: () => Promise<void>) {
  busy = true;
  error = "";
  try {
    await action();
  } catch (e) {
    error = errorMessage(e);
  } finally {
    busy = false;
  }
}

function create(rootSecret: Uint8Array) {
  return run(async () => {
    // A field typed in before the site said it takes no address is hidden.
    const address = site.takesEmail ? email.trim() : "";
    const account = await signUp(rootSecret, address || null);
    // In one step: else `/app` mounts the dashboard for the account first.
    navigate("/app/desktop");
    session.account = account;
  });
}

function restore() {
  return run(async () => {
    const rootSecret = parseRootSecret(pasted);
    if (!(await signIn(rootSecret))) {
      step = { kind: "orphan", rootSecret };
    }
  });
}
</script>

<section class="narrow">
  {#if session.deleted}
    <p role="status">Your account was deleted.</p>
  {/if}

  {#if step.kind === "save" && !admitsNew}
    <h1>Sign-up isn't open yet</h1>
    <p>
      lexe.cloud isn't taking new accounts yet. If you have an account, or
      were invited to make one, use your root secret.
    </p>
    <div class="actions">
      <button type="button" onclick={() => (step = { kind: "restore" })}
        >I have a root secret</button
      >
    </div>
  {:else if step.kind === "save"}
    <h1>Save your root secret</h1>
    <p>
      Your account is this root secret, which only this browser holds. Your
      account pubkey and the key that encrypts your desktop's disk are derived
      from it. Lexe never sees it and cannot recover it, so keep it in a
      password manager or write it down: you need it on any other device.
    </p>
    <Secret rootSecret={newSecret} />
    <form
      onsubmit={(e) => {
        e.preventDefault();
        create(newSecret);
      }}
    >
      {#if site.takesEmail}
        <label>
          Email, for receipts (optional)
          <input type="email" bind:value={email} autocomplete="email" />
        </label>
        <p class="muted small hint">We'll mail it a code to verify it.</p>
      {/if}
      <div class="actions">
        <button type="submit" disabled={busy}
          >I saved it, create my account</button
        >
        <button
          type="button"
          class="secondary"
          onclick={() => (step = { kind: "restore" })}>I have a root secret</button
        >
      </div>
    </form>
  {:else if step.kind === "orphan"}
    {@const rootSecret = step.rootSecret}
    <h1>No account for this root secret yet</h1>
    <p>
      There's no account for this root secret here yet. Create it to continue.
      Its account pubkey is below: if that isn't the one you expected, use
      another root secret.
    </p>
    {#if site.deployEnv === "staging"}
      <p>
        Staging deletes its accounts whenever it is rebuilt. Creating yours
        again keeps the same account pubkey.
      </p>
    {/if}
    {#if !admitsNew}
      <p>
        Sign-up isn't open yet, so only an invited root secret can create its
        account.
      </p>
    {/if}
    <dl>
      <dt>Account pubkey</dt>
      <dd class="mono">{grouped(deriveUserKey(rootSecret).userPk)}</dd>
    </dl>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        create(rootSecret);
      }}
    >
      {#if site.takesEmail}
        <label>
          Email, for receipts (optional)
          <input type="email" bind:value={email} autocomplete="email" />
        </label>
        <p class="muted small hint">We'll mail it a code to verify it.</p>
      {/if}
      <div class="actions">
        <button type="submit" disabled={busy}>Create account</button>
        <button
          type="button"
          class="secondary"
          onclick={() => (step = { kind: "restore" })}
          >Use another root secret</button
        >
      </div>
    </form>
  {:else}
    <h1>Use your root secret</h1>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        restore();
      }}
    >
      <label>
        Your root secret: 64 hex characters
        <textarea
          bind:value={pasted}
          rows="3"
          spellcheck="false"
          autocomplete="off"
        ></textarea>
      </label>
      <div class="actions">
        <button type="submit" disabled={!pasted.trim() || busy}>Continue</button
        >
        <button
          type="button"
          class="secondary"
          onclick={() => (step = { kind: "save" })}>Back</button
        >
      </div>
    </form>
  {/if}

  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}
</section>
