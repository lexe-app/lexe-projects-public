<script lang="ts">
import { clientKind } from "../lib/client";

/**
 * Where to find a mailed code with no mail sent: the fake's code, or the
 * last mail to `email` that the server kept, from `GET /fake/mail`. That
 * may be a notice with no code, so it shows whole. The mail shown is only
 * ever for `email`, and one asked for before a new code was mailed is
 * stale, so a new code takes a new box.
 */
let { email }: { email: string } = $props();

type Mail = { subject: string; text: string };

/**
 * The last mail to an address, once asked for. Null if there is none, and
 * "failed" if it couldn't be read.
 */
let asked = $state<{ to: string; mail: Mail | null | "failed" }>();
const mail = $derived(asked?.to === email ? asked.mail : undefined);

async function showMail() {
  const to = email;
  try {
    const query = new URLSearchParams({ to });
    const response = await fetch(`/fake/mail?${query}`);
    if (response.status === 404) asked = { to, mail: null };
    else if (!response.ok) asked = { to, mail: "failed" };
    else asked = { to, mail: (await response.json()) as Mail };
  } catch {
    asked = { to, mail: "failed" };
  }
}
</script>

{#if clientKind === "fake"}
  <p class="callout" role="note">Demo: the code is 1234-5678.</p>
{:else}
  <div class="callout fake-mail" role="note">
    <div class="head">
      <p>Mail to this address is kept here, not sent.</p>
      <button type="button" class="secondary sm" onclick={showMail}>
        Show the mail
      </button>
    </div>
    <div aria-live="polite">
      {#if mail === null}
        <p>No mail yet.</p>
      {:else if mail === "failed"}
        <p>The mail couldn't be read.</p>
      {:else if mail}
        <p class="subject">{mail.subject}</p>
        <pre class="text">{mail.text}</pre>
      {/if}
    </div>
  </div>
{/if}

<style>
  .fake-mail {
    flex-direction: column;
    gap: var(--space-2);
  }

  .head {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-3);
    align-items: center;
    justify-content: space-between;
    width: 100%;
  }

  .subject {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .text {
    margin: var(--space-1) 0 0;
    font-size: var(--fs-xs);
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
</style>
