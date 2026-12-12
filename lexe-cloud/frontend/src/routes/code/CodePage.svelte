<script lang="ts">
import * as api from "../../lib/api";
import { codeAction, codeFromHash } from "../../lib/email/email";
import Link from "../../lib/Link.svelte";
import { bearer, session } from "../../lib/session.svelte";

/**
 * `/code#<code>`: a code mail's link. In a browser signed in to an account
 * whose email is unverified, it verifies the email with the code; in any
 * other, it shows the code, to enter where the account is signed in. The
 * code rides in the fragment, which no browser sends to a server, so
 * opening the link alone, as a mail scanner does, changes nothing.
 */

// Out of the address bar and the history at once.
const code = codeFromHash(location.hash);
history.replaceState(null, "", location.pathname + location.search);

type Outcome =
  | { kind: "verifying" }
  | { kind: "verified"; email: string }
  | { kind: "failed"; message: string };

let outcome = $state<Outcome>();
let copied = $state(false);

const action = $derived(code ? codeAction(session.account) : null);

$effect(() => {
  if (action !== "verify" || outcome || !code) return;
  outcome = { kind: "verifying" };
  verify(code);
});

async function verify(code: string) {
  try {
    const account = await api.verifyEmail(await bearer(), code);
    session.account = account;
    outcome = { kind: "verified", email: account.email ?? "" };
  } catch (e) {
    outcome = { kind: "failed", message: api.errorMessage(e) };
  }
}

async function copy() {
  if (!code) return;
  try {
    await navigator.clipboard.writeText(code);
    copied = true;
  } catch (e) {
    console.warn("Copy:", e);
  }
}
</script>

<section class="narrow">
  {#if !code}
    <h1>No code here</h1>
    <p>This link holds no code. Use the code in your mail.</p>
  {:else if action === null || outcome?.kind === "verifying"}
    <p class="muted" role="status">Loading…</p>
  {:else if outcome?.kind === "verified"}
    <h1>Email verified</h1>
    <p>Receipts for your lexe.cloud account go to {outcome.email} from now on.</p>
    <p><Link href="/app" class="button">Go to your account</Link></p>
  {:else if outcome?.kind === "failed"}
    <h1>Your code didn't verify</h1>
    <p class="error" role="alert">{outcome.message}</p>
    <p>
      A code works for 10 minutes, and only for the address it was mailed
      to. Send a new code from your account.
    </p>
    <p><Link href="/app" class="button">Go to your account</Link></p>
  {:else}
    <h1>Your code</h1>
    <div class="code">
      <p class="mono">{code}</p>
      <button type="button" class="secondary" onclick={copy}
        >{copied ? "Copied" : "Copy"}</button
      >
    </div>
    <p>
      Enter it under Email in your lexe.cloud account, in the browser where
      you're signed in to it.
    </p>
  {/if}
</section>

<style>
  .code {
    display: flex;
    align-items: center;
    gap: 1rem;
    margin-block: 1rem;
  }

  .code p {
    margin: 0;
    font-size: 2rem;
    font-weight: 600;
    letter-spacing: 0.05em;
  }
</style>
