<script lang="ts">
import { untrack } from "svelte";
import type {
  AccountView,
  SettingsOverview as Overview,
  SettingsCard,
  SettingsRow,
} from "../../wasm/lexe_bot_wasm.js";
import { signOut } from "../lib/actions";
import { device } from "../lib/device.svelte";
import { followLink, navigate, router } from "../lib/router.svelte";
import { dispatch, views } from "../lib/views.svelte";
import AccountNumber from "../ui/AccountNumber.svelte";
import { copyWithToast } from "../ui/clipboard";
import Icon from "../ui/Icon.svelte";
import { fiveClicks } from "./fiveClicks";
import { notificationPermission } from "./notificationPermission.svelte";
import {
  attentionId,
  attentionRow,
  rowId,
  settingsAttention,
  settingsGates,
  settingsValue,
  shownRow,
} from "./overview";
import {
  attentionPath,
  enterDetail,
  fragmentId,
  legacyTarget,
  openPlace,
  rowPath,
  sectionAnchor,
} from "./places";
import type { Section } from "./sections";

/** The Settings cards and warnings supplied by the client. */
let {
  account,
  overview,
  section,
  ondelete,
}: {
  account: AccountView;
  overview: Overview;
  /** The card to focus when opening an old section URL. */
  section: Section | null;
  ondelete: () => void;
} = $props();

const permission = $derived(notificationPermission());
const gates = $derived(settingsGates(permission));
const attention = $derived(
  settingsAttention(overview, device.notify && permission === "denied"),
);
const right = $derived(overview.cards.findIndex((card) => card.kind === "account"));
const columns = $derived(right < 0
  ? [overview.cards]
  : [overview.cards.slice(0, right), overview.cards.slice(right)]);
const chatBack = $derived(
  router.back && /^\/(?:chat\/[a-f0-9]+)?(?:#|$)/.test(router.back)
    ? router.back
    : "/",
);
let root = $state<HTMLElement>();
let heading = $state<HTMLHeadingElement>();

const versionClicked = fiveClicks(() => openPlace("/debug", "version"));

function connectionHome(row: SettingsRow) {
  const { item } = row;
  return item.kind === "connection" || item.kind === "connector" ? item.home : null;
}

function focusOpener(id: string) {
  const lookup = (key: string) => {
    const node = document.getElementById(key);
    return node && root?.contains(node) ? node : null;
  };
  return lookup(id) ??
    (id.startsWith("warning-") ? lookup(attentionRow(id.slice("warning-".length))) : null);
}

$effect(() => {
  if (!root || !heading) return;
  const hash = fragmentId(router.hash);
  untrack(() => moveFocus(hash, section));
});

/** Redirects a saved fragment when its control has moved to another page. */
function moveFocus(hash: string, section: Section | null) {
  if (hash && !hash.startsWith("warning-")) {
    const target = legacyTarget(hash);
    if (target && !focusOpener(hash)) {
      navigate(target, { replace: true });
      return;
    }
  }

  const anchor = hash ? sectionAnchorIfNeeded(hash) : section ? sectionAnchor(section) : "";
  const element = (anchor && focusOpener(anchor)) || heading;
  element?.focus({ preventScroll: true });
  if (anchor) element?.scrollIntoView({ block: "nearest" });
}

function sectionAnchorIfNeeded(id: string) {
  if (focusOpener(id)) return id;
  const old = id === "device" || id === "device-title" ? "this_device" : id;
  return overview.cards.some((card) => card.kind === old) ? `${old}-title` : old;
}

function action(row: SettingsRow) {
  switch (row.item.kind) {
    case "account_number":
      void copyWithToast(account.number.replaceAll(/\s/g, ""), "Account number copied");
      break;
    case "lock":
      dispatch({ kind: "lock" });
      break;
    case "sign_out":
      void signOut(account.email);
      break;
    case "delete_account":
      ondelete();
      break;
  }
}

function isAction({ item }: SettingsRow) {
  return item.kind === "account_number" || item.kind === "lock" ||
    item.kind === "sign_out" || item.kind === "delete_account";
}
</script>

{#snippet rowText(row: SettingsRow)}
  {@const value = settingsValue(row, device.theme, device.sendWith, device.notify, permission)}
  {@const item = row.item}
  {#if item.kind === "add_computer" || item.kind === "connect_service"}
    <Icon name="plus" size={14} />
  {:else if item.kind === "home"}
    {@const home = views.homes.find((home) => home.id === item.home)}
    <Icon name={home?.kind === "cloud" ? "cloud" : "monitor"} size={14} />
  {:else if row.item.kind === "connector"}
    <Icon name="plug" size={14} />
  {/if}
  <span class="label">{row.label}</span>
  {#if value}
    <span class="value">
      {#if item.kind === "account_number"}
        <AccountNumber number={value} />
      {:else}
        {value}
      {/if}
    </span>
  {/if}
  {#if row.item.kind === "account_number"}
    <span class="copy"><Icon name="copy" size={14} /> Copy</span>
  {:else if !isAction(row)}
    <Icon name="chevron" size={14} />
  {/if}
{/snippet}

{#snippet cardRows(card: SettingsCard)}
  {@const rows = card.rows.filter((row) => shownRow(row, gates))}
  {@const grouped = new Set(rows.map(connectionHome).filter(Boolean)).size > 1}
  {#each rows as row, at (rowId(row.item))}
    {@const id = rowId(row.item)}
    {@const home = connectionHome(row)}
    {#if grouped && home && (!at || connectionHome(rows[at - 1]) !== home)}
      <h3>{views.homes.find((item) => item.id === home)?.name ?? "Home unavailable"}</h3>
    {/if}
    {#if isAction(row)}
      <button type="button" {id} class="setting" onclick={() => action(row)}>
        {@render rowText(row)}
      </button>
    {:else}
      {@const href = rowPath(row.item, !!views.bots)}
      <a {id} class="setting" {href} onclick={(e) => enterDetail(e, href, id)}>
        {@render rowText(row)}
      </a>
    {/if}
  {/each}
{/snippet}

<div class="overview" bind:this={root}>
  <div class="sheet">
    <header>
      <a href={chatBack} onclick={(e) => followLink(e, chatBack)}>
        <Icon name="chevron-left" size={16} /> Back to chats
      </a>
      <h1 tabindex="-1" bind:this={heading}>Settings</h1>
    </header>

    {#each attention as warning (attentionId(warning.target))}
      {@const id = `warning-${attentionId(warning.target)}`}
      {@const href = attentionPath(warning.target)}
      <a {id} class="warning" {href} onclick={(e) => enterDetail(e, href, id)}>
        <Icon name="alert" size={16} />
        <span>{warning.label}</span>
        <Icon name="chevron" size={14} />
      </a>
    {/each}

    <div class="columns">
      {#each columns as cards, column (column)}
        <div class="column">
          {#each cards as card (card.kind)}
            <section aria-labelledby={`${card.kind}-title`}>
              <h2 id={`${card.kind}-title`} tabindex="-1">{card.title}</h2>
              {@render cardRows(card)}
            </section>
          {/each}
        </div>
      {/each}
    </div>

    {#if views.settings}
      <button
        type="button"
        class="ghost version"
        id="version"
        onclick={(e) => versionClicked(e.timeStamp)}
      >
        {views.settings.version}
      </button>
    {/if}
  </div>
</div>

<style>
  .overview {
    height: 100%;
    overflow: auto;
  }

  .sheet {
    width: min(1392px, calc(100% - 48px));
    margin: 0 auto;
    padding: var(--space-3) 0;
  }

  header {
    margin-bottom: var(--space-3);
  }

  header a {
    display: inline-flex;
    min-height: 2.75rem;
    align-items: center;
    gap: var(--space-1);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-decoration: none;
  }

  header a:hover {
    text-decoration: underline;
  }

  h1 {
    font-size: 1.5rem;
  }

  h1:focus {
    outline: none;
  }

  .warning {
    display: flex;
    min-height: 2.75rem;
    align-items: center;
    gap: var(--space-2);
    margin-bottom: var(--space-3);
    padding: var(--space-1) var(--space-4);
    border: 1px solid color-mix(in srgb, var(--warn-text) 26%, var(--border));
    border-radius: var(--radius-lg);
    background: var(--warn-card);
    color: var(--warn-text);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
    text-decoration: none;
  }

  .warning span {
    flex: 1;
    overflow-wrap: anywhere;
  }

  .columns {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-6);
  }

  .column {
    display: grid;
    align-content: start;
    gap: var(--space-3);
    min-width: 0;
  }

  section {
    min-width: 0;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  h2 {
    display: flex;
    min-height: 35px;
    align-items: center;
    padding: var(--space-1) var(--space-4) 0;
    font-size: var(--fs-base);
  }

  h3 {
    padding: var(--space-2) var(--space-4) 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .setting {
    display: flex;
    width: 100%;
    min-height: 2.75rem;
    height: auto;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-4);
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--text);
    font-size: var(--fs-sm);
    font-weight: 400;
    text-align: left;
    text-decoration: none;
    white-space: normal;
  }

  .setting + .setting,
  .setting + h3 {
    border-top: 1px solid var(--border);
  }

  .setting:hover {
    background: var(--surface-2);
  }

  .setting:focus-visible,
  h2:focus-visible {
    outline-offset: -2px;
  }

  .setting > :global(svg),
  .warning > :global(svg) {
    flex: none;
  }

  .label {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .value {
    max-width: 55%;
    min-width: 0;
    color: var(--text-muted);
    overflow-wrap: anywhere;
    text-align: right;
  }

  .copy {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
  }

  .version {
    min-height: 2.75rem;
    padding: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  @media (max-width: 1039px) {
    .sheet {
      width: min(680px, calc(100% - 32px));
    }

    .columns {
      grid-template-columns: minmax(0, 1fr);
      gap: var(--space-3);
    }
  }

  @media (max-width: 420px) {
    h2,
    h3,
    .setting,
    .warning {
      padding-inline: var(--space-3);
    }
  }
</style>
