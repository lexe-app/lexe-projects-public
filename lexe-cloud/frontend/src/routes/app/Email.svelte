<script lang="ts">
import * as api from "../../lib/api";
import { emailRow } from "../../lib/email/email";
import FakeMail from "../../lib/email/FakeMail.svelte";
import { bearer, session } from "../../lib/session.svelte";
import { site } from "../../lib/site.svelte";

/**
 * The Account card's Email row: the address for receipts, which the code
 * mailed to it verifies, and which can be changed or removed. A server
 * that takes no address mails no code, so one kept from before can only
 * be removed.
 */
let { account }: { account: api.Account } = $props();

const row = $derived(emailRow(account));

/**
 * How long after a code is mailed the page looks again for the mail
 * provider's refusal of it, which comes after the server's answer.
 */
const REFUSAL_LOOK_MS = 3000;

let editing = $state(false);
let address = $state("");
let code = $state("");
let busy = $state(false);
let error = $state("");
let notice = $state("");
/** Codes mailed from this page, so that a kept mail's box starts empty. */
let mailed = $state(0);

/** Opens or closes the form for a new address, clearing what was said. */
function edit(open: boolean) {
  editing = open;
  error = "";
  notice = "";
}

/** Runs `change`, which answers with the account, and shows it. */
async function run(
  change: (token: string) => Promise<api.Account>,
): Promise<boolean> {
  busy = true;
  error = "";
  notice = "";
  try {
    session.account = await change(await bearer());
    return true;
  } catch (e) {
    error = api.errorMessage(e);
    return false;
  } finally {
    busy = false;
  }
}

/** After a code was mailed: a fresh box for it, and a look for a refusal. */
function codeMailed(said: string) {
  notice = said;
  code = "";
  mailed++;
  setTimeout(async () => {
    const shown = session.account?.email_code;
    if (!shown || shown.mail_kept) return;
    try {
      session.account = await api.getMe(await bearer());
    } catch (e) {
      console.warn("Account:", e);
    }
  }, REFUSAL_LOOK_MS);
}

async function save() {
  const email = address.trim();
  if (await run((token) => api.putEmail(token, email))) {
    editing = false;
    address = "";
    if (session.account?.email_code) codeMailed("We mailed a code to it.");
  }
}

async function resend() {
  if (await run(api.sendEmailCode)) codeMailed("A new code is on its way.");
}

async function verify() {
  const entered = code.trim();
  if (await run((token) => api.verifyEmail(token, entered))) {
    code = "";
    notice = "Verified. Receipts go to it from now on.";
  }
}

async function remove() {
  const sure = confirm(
    "Remove your email? Receipts then show only here, in your account.",
  );
  if (sure && (await run((token) => api.putEmail(token, null)))) {
    notice = "Removed.";
  }
}
</script>

{#if row.kind !== "none"}
  <p class="address">
    {row.email}
    <span class={["pill", row.kind]}>{row.kind}</span>
  </p>
{/if}

{#if !site.takesEmail}
  <div class="actions">
    <button
      type="button"
      class="secondary danger"
      disabled={busy}
      onclick={remove}>Remove</button
    >
  </div>
{:else if row.kind === "none" || editing}
  <form
    onsubmit={(e) => {
      e.preventDefault();
      save();
    }}
  >
    <label>
      {row.kind === "none" ? "Add an address for receipts" : "New address"}
      <input type="email" bind:value={address} autocomplete="email" />
    </label>
    <p class="muted small hint">We'll mail it a code to verify it.</p>
    <div class="actions">
      <button type="submit" disabled={busy || !address.trim()}
        >{row.kind === "none" ? "Add" : "Save"}</button
      >
      {#if editing}
        <button type="button" class="secondary" onclick={() => edit(false)}
          >Cancel</button
        >
      {/if}
    </div>
  </form>
{:else if row.kind === "unverified"}
  {#if row.code?.refused}
    <p class="error">
      Our mail provider won't send to this address: mail to it bounced, or
      was marked as spam. Change it to another.
    </p>
  {:else if row.code}
    <p>
      Enter the code we mailed to it, or open the link in the mail. It works
      for 10 minutes.
    </p>
  {:else}
    <p>No code is on its way to it. Send a new code to verify it.</p>
  {/if}
  <p class="muted small">
    Receipts go to it only once it is verified. Until then they show only
    here.
  </p>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      verify();
    }}
  >
    <label>
      Code
      <input
        type="text"
        bind:value={code}
        autocomplete="one-time-code"
        spellcheck="false"
        placeholder="xxxxxx"
      />
    </label>
    <div class="actions">
      <button type="submit" disabled={busy || !code.trim()}>Verify</button>
      <button type="button" class="secondary" disabled={busy} onclick={resend}
        >Send a new code</button
      >
      <button type="button" class="secondary" onclick={() => edit(true)}
        >Change</button
      >
      <button
        type="button"
        class="secondary danger"
        disabled={busy}
        onclick={remove}>Remove</button
      >
    </div>
  </form>
  {#if row.code?.mail_kept}
    {#key mailed}<FakeMail email={row.email} />{/key}
  {/if}
{:else}
  <div class="actions">
    <button type="button" class="secondary" onclick={() => edit(true)}
      >Change</button
    >
    <button
      type="button"
      class="secondary danger"
      disabled={busy}
      onclick={remove}>Remove</button
    >
  </div>
{/if}

{#if notice}
  <p role="status">{notice}</p>
{/if}
{#if error}
  <p class="error" role="alert">{error}</p>
{/if}

<style>
  .address {
    margin: 0;
  }

  .actions {
    margin-top: 0.75rem;
  }
</style>
