<script lang="ts">
import type { AccountView } from "../../wasm/lexe_bot_wasm.js";
import { router } from "../lib/router.svelte";
import { views } from "../lib/views.svelte";
import { notificationPermission } from "./notificationPermission.svelte";
import { rowId, settingsCards, settingsGates, shownRow } from "./overview";
import SettingsDetail from "./SettingsDetail.svelte";
import SettingsOverview from "./SettingsOverview.svelte";
import type { Section } from "./sections";

/** Shows the overview or the detail named in the current Settings URL. */
let {
  account,
  section,
  ondelete,
}: {
  account: AccountView;
  /** The card named by an old section URL, if any. */
  section: Section | null;
  ondelete: () => void;
} = $props();

const settings = $derived(views.settings);
const overview = $derived(settings?.overview);
const query = $derived(new URLSearchParams(router.search));
const detail = $derived(query.get("detail"));
const action = $derived(query.get("action"));
const gates = $derived(settingsGates(notificationPermission()));
const row = $derived(
  overview &&
    settingsCards(overview)
      .flatMap((card) => card.rows)
      .find((row) => rowId(row.item) === detail && shownRow(row, gates)),
);
</script>

{#if settings && overview}
  {#if detail}
    {#key `${detail}:${action ?? ""}`}
      <SettingsDetail {account} {settings} {row} {detail} {action} />
    {/key}
  {:else}
    <SettingsOverview {account} {overview} {section} {ondelete} />
  {/if}
{:else}
  <p class="loading muted" role="status">Loading Settings…</p>
{/if}

<style>
  .loading {
    padding: var(--space-6) var(--gutter);
  }
</style>
