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
import Menu from "../ui/Menu.svelte";
import LevelLock from "./LevelLock.svelte";
import { turnLevel } from "./level";

/**
 * Picks a model: a button naming the picked one opens a menu of `models`,
 * each with the lock of who can read it and its price against the cheapest
 * model's, or "With a plan" for one the free tier doesn't run, which can't be
 * picked, and where they have prices, "How model prices work", which opens a
 * dialog of them. With `lastUsed`, "Last used" is a choice too, above the
 * models. On Free, only the composer can pick the available model.
 */
let {
  models,
  credits,
  value,
  label,
  field = false,
  home = null,
  chatLevel = null,
  lastUsed,
  onpick,
}: {
  models: ModelView[];
  credits?: CreditsView | null;
  /** The picked model's id. */
  value: string | null;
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
  /** "Last used", offered: whether it is the choice, and its pick. */
  lastUsed?: { chosen: boolean; onpick: () => void };
  onpick: (id: string) => void;
} = $props();

const picked = $derived(
  lastUsed?.chosen
    ? "Last used"
    : (models.find((m) => m.id === value)?.name ?? "Default model"),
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

<div class={["picker", field && "boxed"]}>
  <Menu
    {label}
    triggerLabel="{label}: {picked}"
    triggerClass="ghost pick"
    align="start"
    disabled={!models.length}
  >
    {#snippet trigger()}
      <span class="picked">{picked}</span>
      <Icon name="chevron-down" size={14} />
    {/snippet}
    {#if allClosed}
      <p class="caption">
        Where are Claude and GPT? We offer only models that run in secure
        hardware, where nobody else can read your chats.
      </p>
      <hr />
    {/if}
    {#if available}
      <p class="caption">
        Choose {available.name} for this chat only, even if it’s already checked.
        Your default stays the same.
      </p>
    {/if}
    {#if lastUsed}
      <button
        type="button"
        role="menuitemradio"
        aria-checked={lastUsed.chosen}
        onclick={() => free || lastUsed?.onpick()}
      >
        <Icon name="check" size={16} />
        <span class="name">Last used</span>
      </button>
    {/if}
    {#each rows as { model, level, disabled } (model.id)}
      <button
        type="button"
        role="menuitemradio"
        aria-checked={!disabled && !lastUsed?.chosen && model.id === value}
        {disabled}
        onclick={() => (!free || !lastUsed) && onpick(model.id)}
      >
        <Icon name="check" size={16} />
        <span class="name">{model.name}</span>
        {#if level}
          <LevelLock {level} />
        {/if}
        {#if model.with_plan}
          <span class="cost">{model.with_plan}</span>
        {:else if model.relative_cost !== null}
          <span class="cost">{relativePrice(model.relative_cost)}</span>
        {/if}
      </button>
    {/each}
    {#if hasPrices(models)}
      <hr />
      <button type="button" role="menuitem" onclick={() => (explaining = true)}>
        <Icon name="coins" size={16} />
        How model prices work
      </button>
    {/if}
  </Menu>
</div>

{#if explaining}
  <ModelPricesDialog {models} onclose={() => (explaining = false)} />
{/if}

<style>
  /* The composer's quiet pill, its text in line with the message's. */
  .picker {
    margin-left: calc(-1 * var(--space-2));
  }

  .picker :global(.pick) {
    gap: var(--space-1);
    height: 2rem;
    padding: 0 var(--space-2);
    border-radius: var(--radius);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: var(--fw-label);
  }

  /* A form's field, drawn as its selects are. */
  .boxed {
    margin-left: 0;
  }

  .boxed :global(.pick) {
    justify-content: space-between;
    width: 100%;
    height: auto;
    min-height: 2.75rem;
    padding: var(--space-2) var(--space-3);
    border-color: var(--border-strong);
    background: var(--surface);
    color: var(--text-strong);
    font-size: inherit;
    font-weight: inherit;
  }

  .picked {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .picker :global(.pick > svg) {
    flex: none;
    color: var(--text-muted);
  }

  /* As wide as its longest row, within the screen, where a long name wraps. */
  .picker :global(.items) {
    width: max-content;
    max-width: min(22rem, calc(100vw - 2rem));
  }

  /* Grows for a name on two lines. */
  .picker :global(.items [role="menuitemradio"]) {
    height: auto;
    min-height: 2.25rem;
    padding-block: var(--space-1);
  }

  /* Wraps within the rows' width, so the menu is no wider for it. */
  .caption {
    width: 0;
    min-width: 100%;
    padding: var(--space-2) var(--space-3);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-wrap: pretty;
  }

  [role^="menuitem"] > :global(svg) {
    flex: none;
  }

  [role="menuitemradio"][aria-checked="false"] > :global(svg) {
    visibility: hidden;
  }

  .name {
    min-width: 0;
    line-height: 1.25;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .cost {
    flex: none;
    margin-left: auto;
    padding-left: var(--space-4);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
  }

  @media (max-width: 639px) {
    .picker :global(.items [role="menuitemradio"]) {
      min-height: 2.75rem;
    }
  }
</style>
