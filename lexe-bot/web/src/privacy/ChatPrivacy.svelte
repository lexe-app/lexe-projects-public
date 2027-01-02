<script lang="ts">
import type {
  ModelChoiceOption,
  ModelView,
  PrivacyRestrictionsView,
} from "../../wasm/lexe_bot_wasm.js";
import PickMenu from "../ui/PickMenu.svelte";
import PickRow from "../ui/PickRow.svelte";
import type { ChooseModel } from "./controls";
import SwitchWarning from "./SwitchWarning.svelte";

let {
  chat,
  options,
  models,
  value,
  prompt,
  switching,
  restrictions,
  suppresses = true,
  onchoose,
}: {
  chat: string;
  options: ModelChoiceOption[];
  models: ModelView[];
  value: string | null;
  prompt?: string;
  switching: boolean;
  restrictions?: PrivacyRestrictionsView;
  /** The warning offers to stay away from then on. */
  suppresses?: boolean;
  onchoose: (choice: ChooseModel) => void;
} = $props();

const exposure = {
  tee: "In a TEE",
  zdr: "Outside a TEE",
  unchecked: "Outside a TEE · Unchecked route",
  unknown: "Exposure unknown",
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
      {/if}
    </PickRow>
  {:else}
    <p class="caption">No model choices available.</p>
  {/each}
</PickMenu>

{#if warned && warning && !switching}
  {@const pending = warning}
  <SwitchWarning
    title="Switch this chat to {catalog.get(warned.model)?.name ??
      warned.model}?"
    level={warned.level}
    {restrictions}
    action="Switch model"
    opener={button}
    onconfirm={() => confirm(pending)}
    oncancel={dismiss}
  >
    {#if suppresses}
      <label class="check">
        <input type="checkbox" bind:checked={skip}>
        Don’t show again
      </label>
    {/if}
  </SwitchWarning>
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
