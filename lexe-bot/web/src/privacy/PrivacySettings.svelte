<script lang="ts">
import { onFree } from "../lib/models";
import Switch from "../ui/Switch.svelte";
import {
  type AccountChange,
  type Controls,
  LOCK_SWITCH,
  type Mode,
  options,
  pendingEdit,
  type Request,
  unlockedChoice,
} from "./controls";
import PrivacyPicker from "./PrivacyPicker.svelte";

let {
  view,
  onrequest,
}: { view: Controls; onrequest: Request<AccountChange> } = $props();

const id = $props.id();
const prefs = $derived(view.preferences);
const pending = $derived(pendingEdit(prefs));
const locked = $derived(
  pending?.kind === "tee_only" ? pending.value : prefs.tee_only,
);
const memory = $derived(
  pending?.kind === "non_tee_memory" ? pending.value : prefs.non_tee_memory,
);
const defaults = [
  { mode: "locked", label: "When TEE models only is on" },
  { mode: "unlocked", label: "When TEE models only is off" },
] as const;

function pick(snapshot: Controls, mode: Mode, model: string | null) {
  if (view !== snapshot) return;
  const { defaultsDisabled, available } = options(view, mode);
  if (
    defaultsDisabled ||
    (model !== null && !available.some((m) => m.id === model))
  ) {
    return;
  }
  if (mode === "locked") {
    onrequest(view, { kind: "locked_model", model });
  } else {
    onrequest(view, {
      kind: "unlocked_model",
      value: unlockedChoice(prefs.unlocked_model, model),
    });
  }
}
</script>

<div class="privacy">
  <div>
    <div class="setting">
      <label for={LOCK_SWITCH}>TEE models only</label>
      <Switch
        id={LOCK_SWITCH}
        checked={locked}
        describedby="{id}-rule"
        onchange={(value) => onrequest(view, { kind: "tee_only", value })}
      />
    </div>
    <p class="hint" id="{id}-rule">
      Only send messages to models in secure hardware. You can still read every
      chat. Turning this back on can’t undo earlier sharing.
    </p>
  </div>

  <div>
    <div class="defaults">
      {#each defaults as { mode, label } (mode)}
        <div>
          <div class="label">{label}</div>
          <PrivacyPicker
            {view}
            {mode}
            {label}
            onlast={(snapshot) => pick(snapshot, mode, null)}
            onpick={(snapshot, model) => pick(snapshot, mode, model.id)}
          />
        </div>
      {/each}
    </div>
    <p class="hint">
      Existing chats keep their model.
      {#if onFree(view.models, view.credits)}
        Free keeps your defaults for when you have a plan.
      {/if}
    </p>
  </div>

  <div>
    <div class="setting">
      <label for="{id}-memory">Non-TEE access to memory</label>
      <Switch
        id="{id}-memory"
        checked={memory}
        describedby="{id}-detail"
        disabled={!memory && (!view.memory || locked)}
        onchange={(value) => onrequest(view, { kind: "non_tee_memory", value })}
      />
    </div>
    <p class="hint" id="{id}-detail">
      Let non-TEE models read and change memory. This requires memory on and TEE
      models only off. A chat can still quote earlier memories.
    </p>
  </div>

  {#if pending}
    <p class="hint" role="status">Saving…</p>
  {:else if prefs.last_edit?.outcome.kind === "changed"}
    <p class="hint" role="status">Another device changed this setting first.</p>
  {/if}

  {#if !prefs.warn_on_switch && pending?.kind !== "warn_on_switch"}
    <button
      type="button"
      class="secondary"
      onclick={() => onrequest(view, { kind: "warn_on_switch", value: true })}
    >
      Restore switch confirmations
    </button>
  {/if}
</div>

<style>
.privacy {
  display: grid;
  gap: var(--space-4);
  grid-template-columns: minmax(0, 1fr);
}

.setting {
  display: flex;
  gap: var(--space-2);
  align-items: center;
  justify-content: space-between;
  min-height: 2.75rem;
}

.label,
label {
  color: var(--text-strong);
  font-size: var(--fs-sm);
  font-weight: var(--fw-label);
}

.setting label {
  display: flex;
  flex: 1;
  align-items: center;
  min-height: 2.75rem;
  cursor: pointer;
}

.defaults {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 14rem), 1fr));
  gap: var(--space-3);
  margin-bottom: var(--space-2);
}

.defaults > div {
  min-width: 0;
}

.label {
  margin-bottom: var(--space-2);
}

button {
  justify-self: start;
  height: auto;
  min-height: 2.75rem;
  white-space: normal;
}
</style>
