<script lang="ts">
import type {
  CreditsView,
  HomeView,
  ModelView,
  PrivacyLevelView,
} from "../../wasm/lexe_bot_wasm.js";
import ModelPricesDialog from "../credits/ModelPricesDialog.svelte";
import { relativePrice } from "../lib/format";
import { choices, hasPrices, onFree } from "../lib/models";
import Icon from "../ui/Icon.svelte";
import PickMenu from "../ui/PickMenu.svelte";
import PickRow from "../ui/PickRow.svelte";
import LevelLock from "./LevelLock.svelte";
import { turnLevel } from "./level";

/**
 * Picks a model: a button naming the picked one opens a menu of `models`,
 * each with its privacy lock and plan requirement. "How model prices work"
 * opens the price list. The Settings field also shows relative prices and
 * may offer "Last used" above the models.
 */
let {
  models,
  credits,
  value,
  switching = false,
  prompt,
  label,
  field = false,
  home = null,
  chatLevel = null,
  lastUsed,
  lastModel = null,
  onpick,
}: {
  models: ModelView[];
  credits?: CreditsView | null;
  /** The picked model's id. */
  value: string | null;
  switching?: boolean;
  prompt?: string;
  label: string;
  /** Drawn as a form's field, in place of the composer's quiet pill. */
  field?: boolean;
  /**
   * The home a pick runs on, whose way to the model each lock counts. Without
   * it, or while its way is unknown, no model shows a lock, as in Settings,
   * which can't know where a new chat goes.
   */
  home?: HomeView | null;
  /**
   * The level of the chat the pick is for, if it has one: no lock shows
   * more private than it.
   */
  chatLevel?: PrivacyLevelView | null;
  /** The model name to show beside Last used, when known. */
  lastModel?: string | null;
  /** "Last used", offered: whether it is the choice, and its pick. */
  lastUsed?: { chosen: boolean; onpick: () => void };
  onpick: (id: string) => void;
} = $props();

const CAPTION =
  "Where are Claude and GPT? We offer only models that run in secure " +
  "hardware, where nobody else can read your chats.";

const picked = $derived(
  lastUsed?.chosen
    ? "Last used"
    : (models.find((m) => m.id === value)?.name ??
        (switching && value ? value : "Default model")),
);
const free = $derived(onFree(models, credits));
/** A draft can still name a plan model. Only offer a clear Free choice. */
const available = $derived.by(() => {
  if (!free || lastUsed) return null;
  const allowed = models.filter((m) => m.with_plan === null);
  return allowed.length === 1 && allowed[0].level === "tee" ? allowed[0] : null;
});
/** Each model listed, with its lock, if any. */
const rows = $derived(
  choices(models, value, available?.id).map((model) => ({
    model,
    level: turnLevel(model, home, chatLevel),
    disabled:
      model.with_plan !== null ||
      (free && !lastUsed && model.id !== available?.id),
  })),
);
/** The chat's lock and every lock shown are closed, as the caption says. */
const allClosed = $derived(
  [chatLevel, ...rows.map((row) => row.level)].every(
    (level) => level === null || level === "tee",
  ),
);
/** The dialog of the models' prices is open. */
let explaining = $state(false);
</script>

<PickMenu
  {label}
  picked={prompt ?? picked}
  look={field ? "field" : "pill"}
  caption={!prompt && allClosed ? CAPTION : null}
  disabled={!models.length}
  waits={switching ? "named" : null}
>
  {#if available}
    <p class="caption">
      Choose {available.name} for this chat only, even if it’s already checked.
      Your default stays the same.
    </p>
  {/if}
  {#if lastUsed}
    <PickRow
      name="Last used"
      checked={lastUsed.chosen}
      onpick={() => free || lastUsed?.onpick()}
    >
      {#if lastModel}<span class="last-model">{lastModel}</span>{/if}
    </PickRow>
  {/if}
  {#each rows as { model, level, disabled } (model.id)}
    <PickRow
      name={model.name}
      checked={!disabled && !lastUsed?.chosen && model.id === value}
      {disabled}
      onpick={() => (!free || !lastUsed) && onpick(model.id)}
    >
      {#if level}
        <LevelLock {level} />
      {/if}
      {#if model.with_plan}
        <span class="cost">{model.with_plan}</span>
      {:else if field && model.relative_cost !== null}
        <span class="cost">{relativePrice(model.relative_cost)}</span>
      {/if}
    </PickRow>
  {/each}
  {#if hasPrices(models)}
    <hr />
    <button type="button" role="menuitem" onclick={() => (explaining = true)}>
      <Icon name="coins" size={16} />
      How model prices work
    </button>
  {/if}
</PickMenu>

{#if explaining}
  <ModelPricesDialog {models} onclose={() => (explaining = false)} />
{/if}

<style>
  .cost, .last-model {
    flex: none;
    margin-left: auto;
    padding-left: var(--space-4);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }
</style>
