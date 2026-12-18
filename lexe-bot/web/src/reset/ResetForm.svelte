<script lang="ts">
import type { ErrorView, LinkView } from "../../wasm/lexe_bot_wasm.js";
import { checkPassword } from "../lib/client";
import { when } from "../lib/format";
import { navigate } from "../lib/router.svelte";
import { connected, dispatch, views } from "../lib/views.svelte";
import AuthLayout from "../session/AuthLayout.svelte";
import RecoveryCode from "../session/RecoveryCode.svelte";
import AccountNumber from "../ui/AccountNumber.svelte";
import { bareAccountNumber } from "../ui/accountNumber";
import Icon from "../ui/Icon.svelte";
import PasswordField from "../ui/PasswordField.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * A reset link's form: what the reset deletes and keeps, and a new password,
 * twice. Then the account's new recovery code, as after signing up.
 */
let {
  token,
  link,
  ongone,
}: {
  token: string;
  link: LinkView;
  /** The link turned out dead as it was used. */
  ongone: (error: ErrorView) => void;
} = $props();

/** How long a lost answer waits for its retry. */
const RETRY_MS = 1000;

let password = $state("");
let confirm = $state("");
/** Set once the form is sent, so that its own checks show. */
let checked = $state(false);
/**
 * Where the reset is: waiting for this tab to take the device's account from
 * another, under way, or done.
 */
let stage = $state<"waiting" | "resetting" | "done" | null>(null);
/** Why the last reset failed. */
let error = $state.raw<ErrorView | null>(null);

const session = $derived(views.session);
/** Another tab has the device's account, or this one is taking it. */
const elsewhere = $derived(
  session?.kind === "open_elsewhere" || session?.kind === "starting",
);
/** The account this browser is signed in to, if any. */
const here = $derived(
  session?.kind === "ready"
    ? session.account.number
    : session?.kind === "locked" || session?.kind === "recovery_code"
      ? session.account
      : null,
);
const other = $derived(here !== null && here !== link.account);

const verdict = $derived(checkPassword(password, null));
const mismatch = $derived(
  checked && confirm !== password ? "The passwords don't match." : "",
);
const passwordError = $derived(
  error?.kind === "password" ? error.message : "",
);
const formError = $derived(error && !passwordError ? error.message : "");
const busy = $derived(stage === "waiting" || stage === "resetting");

function submit(e: SubmitEvent) {
  e.preventDefault();
  if (stage === "resetting" || stage === "done") return;
  checked = true;
  if (confirm !== password) return;
  if (!elsewhere) return send();
  stage = "waiting";
  dispatch({ kind: "use_here" });
}

// Once this tab has the device's account, send the reset, unless that
// shows only now that another account is signed in here: the user reads
// so first, and sends again.
$effect(() => {
  if (stage !== "waiting" || elsewhere) return;
  stage = null;
  if (!other) send();
});

async function send() {
  stage = "resetting";
  error = null;
  const client = await connected();
  const reset = () => client.reset(token, password);
  try {
    // A lost answer is retried once with the same password, which the core
    // then recognizes as the same reset.
    await reset().catch(async (e: ErrorView) => {
      if (e.kind !== "network") throw e;
      await new Promise((resolve) => setTimeout(resolve, RETRY_MS));
      return reset();
    });
    stage = "done";
  } catch (e) {
    stage = null;
    const failed = e as ErrorView;
    if (failed.kind === "link_gone") ongone(failed);
    else error = failed;
  }
}

/** The new account's recovery code showed. */
let coded = false;

// Once the recovery code is saved, the account opens.
$effect(() => {
  if (stage !== "done") return;
  if (session?.kind === "recovery_code") coded = true;
  else if (coded && session?.kind === "ready") {
    navigate("/", { replace: true });
  }
});
</script>

<AuthLayout>
  {#if stage === "done" && session?.kind === "recovery_code"}
    <!-- The link was mailed to the account, so it has an email. -->
    <RecoveryCode
      account={session.account}
      code={session.code}
      email={session.email}
      hasEmail
      {password}
    />
  {:else}
    <form class="reset" onsubmit={submit} novalidate>
      <h1>Reset account <AccountNumber number={link.account} /></h1>
      <p class="lead">
        You keep the number, the plan and the credits. The chats, files,
        Cloud's computer and connections are deleted for good, and a connected
        wallet is disconnected. Nobody, lexe.bot included, can bring back what
        is deleted.
      </p>

      {#if here === link.account}
        <p class="callout" role="note">
          This browser is signed in to this account. The browser stays signed
          in, with the new password.
        </p>
      {:else if here}
        <p class="callout warn" role="note">
          This browser is signed in to account <AccountNumber number={here} />.
          The reset signs this browser out of that account, and that account
          loses nothing.
        </p>
      {/if}

      {#if formError}
        <div class="callout bad" role="alert">
          <Icon name="alert" size={16} />
          <p>{formError}</p>
        </div>
      {/if}

      <!-- For password managers, which file a password by its account. -->
      <input
        type="text"
        autocomplete="username"
        value={bareAccountNumber(link.account)}
        hidden
        readonly
      />
      <PasswordField
        label="New password"
        autocomplete="new-password"
        error={passwordError}
        {verdict}
        hint="Use a long, unusual password, such as a few random words."
        disabled={busy}
        bind:value={password}
      />
      <PasswordField
        label="Confirm password"
        autocomplete="new-password"
        error={mismatch}
        disabled={busy}
        bind:value={confirm}
      />

      <!-- Busy, not disabled, so that focus stays on it while it works. -->
      <button type="submit" class="wide danger" aria-disabled={busy}>
        {#if busy}<Spinner size={14} />{/if}
        Reset account
      </button>
      <p class="hint" role="status">
        {#if stage === "resetting"}
          Resetting the account. The reset takes a few seconds on purpose, so
          that guessing your password takes far longer.
        {:else}
          This link works until {when(link.expires_at * 1000)}.
        {/if}
      </p>
    </form>
  {/if}
</AuthLayout>

<style>
  .reset {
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

  .hint {
    margin-top: calc(-1 * var(--space-3));
    text-align: center;
  }
</style>
