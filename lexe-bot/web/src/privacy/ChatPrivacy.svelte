<script lang="ts">
import type {
  ModelChoiceOption,
  ModelView,
  PrivacyRestrictionsView,
} from "../../wasm/lexe_bot_wasm.js";
import PickMenu from "../chat/PickMenu.svelte";
import PickRow from "../chat/PickRow.svelte";
import { relativePrice } from "../lib/format";
import type { ChooseModel } from "./controls";
import PrivacyDialog from "./PrivacyDialog.svelte";

let {
  chat,
  options,
  models,
  value,
  prompt,
  switching,
  restrictions,
  onchoose,
}: {
  chat: string;
  options: ModelChoiceOption[];
  models: ModelView[];
  value: string | null;
  prompt?: string;
  switching: boolean;
  restrictions?: PrivacyRestrictionsView;
  onchoose: (choice: ChooseModel) => void;
} = $props();

const exposure = {
  tee: "In a TEE",
  zdr: "Outside a TEE",
  unchecked: "Outside a TEE · Unchecked route",
  unknown: "Exposure unknown",
};
const nextMessage = {
  tee: "Your next message goes only to a model in checked secure hardware.",
  zdr: "The model’s host can read your next message outside a TEE.",
  unchecked:
    "Whoever runs the model can read your next message. This home connects directly without checking the route.",
  unknown: "We can’t tell who can read your next message on this route.",
};

let button = $state<HTMLButtonElement>();
type Choice = Omit<ChooseModel, "warning">;
let warning = $state.raw<Choice | null>(null);
let skip = $state(false);

const catalog = $derived(new Map(models.map((model) => [model.id, model])));
const picked = $derived(
  value ? (catalog.get(value)?.name ?? value) : "Default model",
);
const warned = $derived.by(() => {
  const pending = warning;
  if (!pending || pending.chat !== chat) return;
  return options.find(
    (option) =>
      option.model === pending.model &&
      option.seen === pending.seen &&
      option.warns &&
      !unavailable(option),
  );
});

function unavailable(option: ModelChoiceOption): string | null {
  if (option.unavailable !== null) return option.unavailable;
  if (restrictions?.tee_only && option.level !== "tee") {
    return "TEE models only is on.";
  }
  return option.seen === null ? "Unavailable on this home." : null;
}

function pick(model: string, seen: string | null) {
  const option = options.find((option) => option.model === model);
  if (
    !option ||
    seen === null ||
    option.seen !== seen ||
    unavailable(option) ||
    switching
  )
    return;
  const choice: Choice = { kind: "choose_model", chat, model, seen };
  if (option.level === "tee" || !option.warns) {
    onchoose({ ...choice, warning: "none" });
  } else {
    skip = false;
    warning = choice;
  }
}

function dismiss() {
  warning = null;
}

function confirm(pending: Choice) {
  if (warning !== pending || !warned || switching) return;
  onchoose({
    ...pending,
    warning: skip ? "confirmed_and_suppress" : "confirmed",
  });
  dismiss();
}

// Discard the confirmation when its option changes, even if it later comes back.
$effect(() => {
  if (warning && (!warned || switching)) dismiss();
});
</script>

<PickMenu
  label="Model"
  picked={prompt ?? picked}
  waits={switching ? "named" : null}
  touchTarget
  bind:button
>
  {#each options as option (option.model)}
    {@const model = catalog.get(option.model)}
    {@const reason = unavailable(option)}
    <PickRow
      name={model?.name ?? option.model}
      checked={option.model === value}
      disabled={reason !== null}
      onpick={() => pick(option.model, option.seen)}
    >
      {#snippet detail()}
        <span class="detail">{exposure[option.level ?? "unknown"]}</span>
        {#if reason}
          <span class="detail">{reason}</span>
        {/if}
      {/snippet}
      {#if model?.with_plan}
        <span class="cost">{model.with_plan}</span>
      {:else if model?.relative_cost != null}
        <span class="cost">{relativePrice(model.relative_cost)}</span>
      {/if}
    </PickRow>
  {:else}
    <p class="caption">No model choices available.</p>
  {/each}
</PickMenu>

{#if warned && warning && !switching}
  {@const pending = warning}
  <PrivacyDialog
    title="Switch this chat to {catalog.get(warned.model)?.name ??
      warned.model}?"
    cancel="Cancel"
    opener={button}
    oncancel={dismiss}
  >
    <p>{nextMessage[warned.level ?? "unknown"]}</p>
    <p>
      Your next message can include this chat’s history, attachments, summaries
      and tool results, including memories quoted in them.
      {#if restrictions?.non_tee_memory_allowed}
        It can also include new shared memory.
      {/if}
    </p>
    <p>Switching back can’t undo what you send.</p>
    <label class="check">
      <input type="checkbox" bind:checked={skip}>
      Don’t show again
    </label>
    {#snippet actions()}
      <button type="button" onclick={() => confirm(pending)}>
        Switch model
      </button>
    {/snippet}
  </PrivacyDialog>
{/if}

<style>
.detail,
.cost {
  color: var(--text-muted);
  font-size: var(--fs-xs);
  font-weight: normal;
}

.detail {
  line-height: 1.35;
  white-space: normal;
}

.cost {
  flex: none;
  margin-left: auto;
  font-variant-numeric: tabular-nums;
}

.check {
  min-height: 2.75rem;
  cursor: pointer;
}
</style>
