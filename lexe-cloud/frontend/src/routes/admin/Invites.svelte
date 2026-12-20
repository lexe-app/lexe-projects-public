<script lang="ts">
import * as api from "../../lib/api";
import { ago, date, short } from "../../lib/format";
import { inviteLink } from "../../lib/invite";
import { bearer } from "../../lib/session.svelte";
import { inviteState } from "./invites";

/**
 * The invites card: "New invite" makes one and shows its link, once, and
 * the table lists every invite, newest first, with a Revoke for each that
 * a sign-up may still use. `onchange` reloads `invites`.
 */
let {
  invites,
  onchange,
}: { invites: api.InviteRow[]; onchange: () => Promise<void> } = $props();

let note = $state("");
let making = $state(false);
let error = $state("");
/** The invite just made: its link, which nothing shows again. */
let made = $state<{ link: string; expiresAt: number } | null>(null);
let copied = $state(false);

async function create(e: SubmitEvent) {
  e.preventDefault();
  making = true;
  error = "";
  try {
    const invite = await api.createInvite(await bearer(), note.trim() || null);
    made = {
      link: inviteLink(location.origin, invite.code),
      expiresAt: invite.expires_at,
    };
    copied = false;
    note = "";
    await onchange();
  } catch (e) {
    error = api.errorMessage(e);
  } finally {
    making = false;
  }
}

async function copy() {
  if (!made) return;
  try {
    await navigator.clipboard.writeText(made.link);
    copied = true;
  } catch (e) {
    console.warn("Copy:", e);
  }
}

async function revoke(invite: api.InviteRow) {
  const name = invite.note ? `"${invite.note}"` : "this invite";
  if (!confirm(`Revoke ${name}? Its link stops working.`)) return;
  try {
    await api.revokeInvite(await bearer(), invite.id);
    await onchange();
  } catch (e) {
    error = api.errorMessage(e);
  }
}
</script>

<h2>Invites</h2>
<form class="new-invite" onsubmit={create}>
  <input
    type="text"
    maxlength={api.MAX_INVITE_NOTE_LEN}
    placeholder="Who it's for (optional)"
    aria-label="Note, for your own memory of who the invite is for"
    bind:value={note}
  />
  <button type="submit" class="small" disabled={making}
    >{making ? "Making…" : "New invite"}</button
  >
</form>
{#if made}
  <div class="secret made">
    <div>
      <p class="small">
        It works once, for 7 days, until {date(made.expiresAt)}. Copy it now:
        it isn't shown again.
      </p>
      <pre>{made.link}</pre>
    </div>
    <button type="button" class="secondary small" onclick={copy}
      >{copied ? "Copied" : "Copy"}</button
    >
  </div>
{/if}
{#if error}
  <p class="error" role="alert">{error}</p>
{/if}
<div class="table-scroll">
  <table>
    <thead>
      <tr>
        <th scope="col">Note</th>
        <th scope="col">Made</th>
        <th scope="col">Expires</th>
        <th scope="col">State</th>
      </tr>
    </thead>
    <tbody>
      {#each invites as invite (invite.id)}
        {@const state = inviteState(invite, Date.now() / 1000)}
        <tr>
          <td>{invite.note ?? ""}</td>
          <td title={date(invite.created_at)}>{ago(invite.created_at)}</td>
          <td>{date(invite.expires_at)}</td>
          <td>
            {#if state.kind === "used"}
              <span title={date(state.at)}
                >Used by <span class="mono" title={state.by}
                  >{short(state.by)}</span
                ></span
              >
            {:else if state.kind === "revoked"}
              <span class="muted" title={date(state.at)}>Revoked</span>
            {:else if state.kind === "lapsed"}
              <span class="muted">Lapsed</span>
            {:else}
              <button
                type="button"
                class="secondary small danger"
                onclick={() => revoke(invite)}>Revoke</button
              >
            {/if}
          </td>
        </tr>
      {:else}
        <tr>
          <td colspan="4" class="muted">No invites yet.</td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<style>
  .new-invite {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-bottom: 0.75rem;
  }

  .new-invite input {
    flex: 0 1 24rem;
    min-width: 0;
    padding-block: 0.375rem;
    font-size: 0.875rem;
  }

  .made p {
    margin: 0 0 0.5rem;
  }

  /* A link breaks anywhere rather than widen the page. */
  .made pre {
    max-width: none;
    overflow-wrap: anywhere;
  }
</style>
