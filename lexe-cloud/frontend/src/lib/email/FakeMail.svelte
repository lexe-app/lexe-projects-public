<script lang="ts">
/**
 * Where to find a code with no mail sent: the last mail to `email` that
 * the server kept, from `GET /fake/mail`, as in dev and on staging. A mail
 * read before a new code was mailed is stale, so a new code takes a new
 * box.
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

<div class="notice fake-mail" role="note">
  <div class="head">
    <p>Mail to this address is kept here, not sent.</p>
    <button type="button" class="secondary small" onclick={showMail}
      >Show the mail</button
    >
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

<style>
  .fake-mail {
    margin-top: 1rem;
  }

  .head {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 0.75rem;
    align-items: center;
    justify-content: space-between;
  }

  .head p {
    margin: 0;
  }

  .subject {
    font-weight: 600;
  }

  .text {
    margin: 0.25rem 0 0;
    font-size: 0.8125rem;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
</style>
