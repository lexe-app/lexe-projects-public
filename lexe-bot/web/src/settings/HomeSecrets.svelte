<script lang="ts">
import type {
  HomeView,
  SecretFieldView,
  SecretView,
} from "../../wasm/lexe_bot_wasm.js";
import { dispatch, views } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import {
  deleteDialog,
  fieldError,
  savingWait,
  secretsBlock,
  USES,
  usesLine,
} from "./secrets";

/**
 * The secrets a cloud home keeps for its agent to use by name, in
 * Settings: each with its uses and sites, never a value, and the form that
 * adds one. A machine home keeps none, which one line says.
 */
let { home }: { home: HomeView } = $props();

const id = $derived(secretsBlock(home.id));
const change = $derived(home.secrets.change);
const saving = $derived(change?.state.kind === "saving");
/** What a change being saved waits for, if anything. */
const wait = $derived(saving ? savingWait(home, views.credits) : null);
/** A refusal of the form's, by its field. */
const put = $derived(change?.deleting ? null : change);
const error = (field: SecretFieldView | null) => fieldError(put, field);
/** Why the last delete failed. */
const unDeleted = $derived(change?.deleting ? fieldError(change, null) : null);

let adding = $state(false);
let name = $state("");
/** The value typed, until the client accepts it or the form closes. */
let value = $state("");
const used = $state({ request: false, program: false, page: false });
/** The sites serve requests and pages alike. */
const hasSites = $derived(used.request || used.page);
let sites = $state("");
/** A Save whose value the client hasn't accepted yet. */
let pending = false;
/** A put whose value the form let go of failed: it is to be typed again. */
const retype = $derived(put?.accepted && put.state.kind === "failed");

// The client has the value to send, so the form lets go of it, whatever
// the home answers. `pending` isn't state, so `put` is read first: the
// effect reruns only on what it read.
$effect(() => {
  if (!put?.accepted || !pending) return;
  pending = false;
  value = "";
});

// A change the home made shows in the list, so it shows here no more, and
// a put's form closes with its value.
$effect(() => {
  if (change?.state.kind !== "done") return;
  if (!change.deleting) close();
  dispatch({ kind: "dismiss_secret_change", home: home.id });
});

function close() {
  adding = false;
  name = "";
  value = "";
  sites = "";
  used.request = false;
  used.program = false;
  used.page = false;
}

function cancel() {
  close();
  if (put && !saving) dispatch({ kind: "dismiss_secret_change", home: home.id });
}

function save(e: SubmitEvent) {
  e.preventDefault();
  if (saving) return;
  pending = true;
  dispatch({
    kind: "put_secret",
    home: home.id,
    name: name.trim(),
    value,
    uses: USES.map(({ use }) => use).filter((use) => used[use]),
    sites: hasSites ? sites : "",
  });
}

async function remove(secret: SecretView) {
  if (!(await confirmDialog(deleteDialog(home, secret.name)))) return;
  dispatch({ kind: "delete_secret", home: home.id, name: secret.name });
}
</script>

{#if home.kind !== "cloud"}
  <p class="hint quiet" {id}>Only lexe.bot's cloud home keeps secrets.</p>
{:else}
  <div class="secrets" {id} tabindex="-1">
    <h4 id="{id}-title">Secrets</h4>
    <p class="hint">
      Keys and tokens your agent uses by name. Add one here, never in a chat.
    </p>
    {#if home.secrets.kept.length}
      <ul aria-labelledby="{id}-title">
        {#each home.secrets.kept as secret (secret.name)}
          {@const deleting =
            saving && change?.deleting && change.name === secret.name}
          <li>
            <Icon name="key" size={16} />
            <div class="text">
              <p class="name">{secret.name}</p>
              <p class="muted small">{usesLine(secret)}</p>
            </div>
            <button
              type="button"
              class="ghost sm delete"
              disabled={saving}
              onclick={() => remove(secret)}
            >
              {deleting ? "Deleting…" : "Delete"}
            </button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="muted small">None yet.</p>
    {/if}
    {#if unDeleted}<p class="error-text" role="alert">{unDeleted}</p>{/if}
    {#if wait}
      <div class="callout" role="status">
        <Icon name="cloud" size={16} />
        <p>{wait}</p>
      </div>
    {/if}
    {#if adding}
      <form
        class="add"
        aria-labelledby="{id}-add"
        autocomplete="off"
        onsubmit={save}
      >
        <h5 id="{id}-add">Add a secret</h5>
        <div class="field">
          <label for="{id}-name">Name</label>
          <input
            id="{id}-name"
            type="text"
            autocomplete="off"
            autocapitalize="none"
            spellcheck="false"
            placeholder="stripe-key"
            aria-invalid={!!error("name")}
            aria-describedby="{id}-name-note"
            bind:value={name}
          />
          {#if error("name")}
            <p class="error-text" id="{id}-name-note">{error("name")}</p>
          {:else}
            <p class="hint" id="{id}-name-note">
              Lowercase letters, digits and hyphens. Your agent calls it by
              this name.
            </p>
          {/if}
        </div>
        <div class="field">
          <label for="{id}-value">Value</label>
          <!-- Not a login: no password manager is to offer to keep it. -->
          <input
            id="{id}-value"
            type="password"
            autocomplete="off"
            autocapitalize="none"
            spellcheck="false"
            data-1p-ignore
            data-lpignore="true"
            data-bwignore
            aria-invalid={!!error("value")}
            aria-describedby="{id}-value-note"
            bind:value
          />
          {#if error("value")}
            <p class="error-text" id="{id}-value-note">{error("value")}</p>
          {:else}
            <p class="hint" id="{id}-value-note">
              {retype
                ? "Type the value again."
                : "Never shown again, here or anywhere."}
            </p>
          {/if}
        </div>
        <fieldset aria-describedby="{id}-uses-note">
          <legend>Where your agent may use it</legend>
          {#each USES as choice (choice.use)}
            <label class="check">
              <input type="checkbox" bind:checked={used[choice.use]} />
              <span>
                {choice.label}
                <span class="hint">{choice.line}</span>
              </span>
            </label>
          {/each}
          {#if hasSites}
            <div class="field">
              <label for="{id}-sites">Sites, one per line</label>
              <textarea
                id="{id}-sites"
                rows="2"
                autocapitalize="none"
                spellcheck="false"
                placeholder="api.example.com"
                aria-invalid={!!error("sites")}
                aria-describedby="{id}-sites-note"
                bind:value={sites}
              ></textarea>
              {#if error("sites")}
                <p class="error-text" id="{id}-sites-note">{error("sites")}</p>
              {:else if used.page}
                <p class="hint" id="{id}-sites-note">
                  For a page, the exact site it is on, such as
                  accounts.example.com.
                </p>
              {/if}
            </div>
          {/if}
          {#if error("uses")}
            <p class="error-text" id="{id}-uses-note">{error("uses")}</p>
          {/if}
        </fieldset>
        {#if error(null)}<p class="error-text" role="alert">{error(null)}</p>{/if}
        <div class="actions">
          <button type="submit" class="sm" disabled={saving}>
            {saving ? "Saving…" : "Save"}
          </button>
          <button type="button" class="ghost sm" onclick={cancel}>
            Cancel
          </button>
        </div>
      </form>
    {:else}
      <div class="actions">
        <button
          type="button"
          class="secondary sm"
          disabled={saving}
          onclick={() => (adding = true)}
        >
          Add a secret
        </button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .secrets,
  .add {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .secrets,
  .quiet {
    padding-top: var(--space-3);
    border-top: 1px solid var(--border);
  }

  .secrets:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: var(--space-1);
  }

  h4,
  h5,
  legend {
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    gap: var(--space-2) var(--space-3);
    align-items: flex-start;
  }

  li > :global(svg) {
    margin-top: 0.2rem;
    color: var(--text-muted);
  }

  .text {
    flex: 1;
    min-width: 0;
  }

  .name {
    color: var(--text-strong);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  .delete {
    color: var(--bad);
  }

  fieldset {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-bottom: var(--space-2);
    padding: 0;
  }

  .check .hint {
    display: block;
    font-weight: 400;
  }

  textarea {
    resize: vertical;
    font-size: var(--fs-sm);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
