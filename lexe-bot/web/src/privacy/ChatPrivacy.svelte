<script lang="ts">
import type { ModelView } from "../../wasm/lexe_bot_wasm.js";
import { options, type PrivacyView, type Request } from "./controls";
import PrivacyDialog from "./PrivacyDialog.svelte";
import PrivacyPicker from "./PrivacyPicker.svelte";

let {
  view,
  onrequest,
  blocked,
  ondismiss,
}: {
  view: PrivacyView;
  onrequest: Request;
  /** The owner reports a send blocked by TEE models only on this snapshot. */
  blocked: PrivacyView | null;
  ondismiss: () => void;
} = $props();

type Warning = { snapshot: PrivacyView; target: ModelView; skip: boolean };
let warning = $state.raw<Warning | null>(null);
let choosing = $state.raw<PrivacyView | null>(null);

const choices = $derived(options(view, "chat"));
const current = $derived(choices.selected);

function pick(snapshot: PrivacyView, target: ModelView, confirmed?: Warning) {
  if (view !== snapshot || !view.chat) return;
  if (!choices.available.includes(target)) return;

  const choice = { chat: view.chat.id, model: target.id };
  if (target.level === "tee") {
    onrequest(view, { kind: "tee", ...choice });
  } else if (view.preferences.warnOnSwitch === false) {
    onrequest(view, { kind: "warningOff", ...choice });
  } else if (confirmed) {
    onrequest(view, { kind: "confirmed", ...choice, skip: confirmed.skip });
  } else {
    warning = { snapshot, target, skip: false };
  }
}

function confirm(pending: Warning) {
  if (warning !== pending) return;
  warning = null;
  pick(pending.snapshot, pending.target, pending);
}

function dismiss() {
  choosing = null;
  ondismiss();
}
</script>

<PrivacyPicker {view} label="Model" mode="chat" onpick={pick} />

{#if blocked === view && view.chat && view.preferences.teeOnly}
  <PrivacyDialog
    title={choosing === view ? "Choose a TEE model" : "Message not sent"}
    cancel="Dismiss"
    oncancel={dismiss}
  >
    {#if choosing === view}
      {#each choices.available as model (model.id)}
        <button
          type="button"
          class="secondary"
          onclick={() => {
            if (blocked !== view) return;
            pick(blocked, model);
            dismiss();
          }}
        >
          {model.name}
        </button>
      {:else}
        <p>No TEE model is available. Your draft is still here.</p>
      {/each}
    {:else}
      <p>
        {#if current?.level === "zdr"}
          This chat uses {current.name}, a non-TEE model. TEE models only is on.
        {:else}
          This chat’s model is unavailable or hasn’t been checked.
        {/if}
        You can still read this chat. Your draft won’t send automatically.
      </p>
      <button type="button" onclick={() => (choosing = view)}>
        Choose a TEE model
      </button>
      {#if current?.level === "zdr"}
        <button
          type="button"
          class="secondary"
          onclick={() => {
            if (blocked !== view) return;
            onrequest(view, { kind: "teeOnly", value: false });
            dismiss();
          }}
        >
          Turn off TEE models only
        </button>
      {/if}
    {/if}
  </PrivacyDialog>
{:else if warning && warning.snapshot === view}
  {@const pending = warning}
  <PrivacyDialog
    title="Switch this chat to {pending.target.name}?"
    cancel="Cancel"
    oncancel={() => (warning = null)}
  >
    <p>
      On your next message, the host of {pending.target.name} can read this
      chat’s history, attachments and tool results, including memories quoted
      earlier, even if memory access is off.
    </p>
    <p>
      The host promises zero data retention (ZDR), but may keep content its
      safety checks flag. Switching back can’t undo what you share.
    </p>
    <label class="check">
      <input
        type="checkbox"
        checked={pending.skip}
        onchange={(event) =>
          (warning = { ...pending, skip: event.currentTarget.checked })}
      >
      Don’t show again
    </label>
    {#snippet actions()}
      <button type="button" onclick={() => confirm(pending)}>
        Switch model
      </button>
    {/snippet}
  </PrivacyDialog>
{/if}
