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
 * adds one or changes one's uses. A machine home keeps none, which one line
 * says.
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

/** The form open: one that adds a secret, or edits the named one's uses. */
let form = $state<{ kind: "add" } | { kind: "edit"; name: string } | null>(
  null,
);
/** A refusal of no field the form shows: an edit has no name's. */
const general = $derived(
  error(null) ?? (form?.kind === "edit" ? error("name") : null),
);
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
// the form that asked it closes, a put's with its value.
$effect(() => {
  if (change?.state.kind !== "done") return;
  if (!change.deleting) close();
  dispatch({ kind: "dismiss_secret_change", home: home.id });
});

function close() {
  form = null;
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

/** Opens the form that adds a secret, in place of any other. */
function add() {
  cancel();
  form = { kind: "add" };
}

/** Opens the form that edits `secret`'s uses, as they are, in place of any. */
function edit(secret: SecretView) {
  cancel();
  form = { kind: "edit", name: secret.name };
  for (const { use } of USES) used[use] = secret.uses.includes(use);
  sites = secret.sites.join("\n");
}

function save(e: SubmitEvent) {
  e.preventDefault();
  if (saving || !form) return;
  const uses = USES.map(({ use }) => use).filter((use) => used[use]);
  const named = hasSites ? sites : "";
  if (form.kind === "edit") {
    dispatch({
      kind: "set_secret_uses",
      home: home.id,
      name: form.name,
      uses,
      sites: named,
    });
    return;
  }
  pending = true;
  dispatch({
    kind: "put_secret",
    home: home.id,
    name: name.trim(),
    value,
    uses,
    sites: named,
  });
}

async function remove(secret: SecretView) {
  if (!(await confirmDialog(deleteDialog(home, secret.name)))) return;
  dispatch({ kind: "delete_secret", home: home.id, name: secret.name });
}
</script>

{#if home.kind !== "cloud"}
  <div class="none" {id}>
    <h4>Secrets</h4>
    <p class="hint">Only Cloud keeps secrets.</p>
  </div>
{:else}
  <div class="secrets" {id} tabindex="-1">
    <h4 id="{id}-title">Secrets</h4>
    <p class="hint">
      Secrets are keys and tokens that your agent uses by name. Add a secret
      here, never in a chat.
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
            {#if home.secrets.sets_uses}
              <button
                type="button"
                class="ghost sm edit"
                disabled={saving}
                onclick={() => edit(secret)}
              >
                Edit
              </button>
            {/if}
            <button
              type="button"
              class="ghost sm end delete"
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
    {#if form}
      <form
        class="add"
        aria-labelledby="{id}-form"
        autocomplete="off"
        onsubmit={save}
      >
        {#if form.kind === "edit"}
          <hgroup>
            <h5 id="{id}-form">Edit {form.name}</h5>
            <p class="hint">The value stays as it is.</p>
          </hgroup>
        {:else}
          <h5 id="{id}-form">Add a secret</h5>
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
                Use lowercase letters, digits and hyphens. Your agent calls the
                secret by this name.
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
                  : "lexe.bot never shows the value again, here or anywhere."}
              </p>
            {/if}
          </div>
        {/if}
        <fieldset aria-describedby="{id}-uses-note">
          <legend>Where your agent may use the secret</legend>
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
                  For a page, enter the page's exact site, such as
                  accounts.example.com.
                </p>
              {/if}
            </div>
          {/if}
          {#if error("uses")}
            <p class="error-text" id="{id}-uses-note">{error("uses")}</p>
          {/if}
        </fieldset>
        {#if general}<p class="error-text" role="alert">{general}</p>{/if}
        <div class="actions">
          <button type="submit" class="sm" disabled={saving}>
            {saving ? "Saving…" : "Save"}
          </button>
          <button type="button" class="ghost sm" onclick={cancel}>
            Cancel
          </button>
        </div>
      </form>
    {/if}
    {#if !form}
      <div class="actions">
        <button
          type="button"
          class="secondary sm"
          disabled={saving}
          onclick={add}
        >
          Add a secret
        </button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .secrets,
  .none,
  .add {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .secrets:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: var(--space-1);
  }

  h5,
  legend {
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  /* The edit form's hint sits right under its heading. */
  hgroup h5 {
    margin-bottom: 0;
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

  /* Edit's words stand as far from Delete's as Save stands from Cancel's:
     the actions' gap, then Delete's border and padding. */
  .edit {
    margin-right: calc(var(--space-2) - 2 * var(--space-3) - 1px);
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
