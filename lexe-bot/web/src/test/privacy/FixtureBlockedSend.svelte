<script lang="ts">
import type {
  AccountChange,
  ChooseModel,
  Request,
} from "../../privacy/controls";
import PrivacyDialog from "../../privacy/PrivacyDialog.svelte";
import type { FixtureControls } from "./adapter";

let {
  view,
  onrequest,
  ondismiss,
}: {
  view: FixtureControls;
  onrequest: Request<AccountChange | ChooseModel>;
  ondismiss: () => void;
} = $props();

let choosing = $state(false);
const current = $derived(view.models.find((m) => m.id === view.chat?.model));
const tee = $derived(
  view.models.filter((m) => m.level === "tee" && !m.with_plan),
);

function dismiss() {
  choosing = false;
  ondismiss();
}
</script>

<PrivacyDialog
  title={choosing ? "Choose a TEE model" : "Message not sent"}
  cancel="Dismiss"
  oncancel={dismiss}
>
  {#if choosing && view.chat}
    {@const chat = view.chat.id}
    {#each tee as model (model.id)}
      <button
        type="button"
        class="secondary"
        onclick={() => {
          onrequest(view, {
            kind: "choose_model",
            chat,
            model: model.id,
            seen: view.preferences.seen,
            warning: "none",
          });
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
        This chat uses {current.name}, a model outside a TEE. TEE models only is
        on.
      {:else}
        This chat’s model is unavailable or hasn’t been checked.
      {/if}
      You can still read this chat. Your draft won’t send automatically.
    </p>
    <button type="button" onclick={() => (choosing = true)}>
      Choose a TEE model
    </button>
    {#if current?.level === "zdr"}
      <button
        type="button"
        class="secondary"
        onclick={() => {
          onrequest(view, { kind: "tee_only", value: false });
          dismiss();
        }}
      >
        Turn off TEE models only
      </button>
    {/if}
  {/if}
</PrivacyDialog>
