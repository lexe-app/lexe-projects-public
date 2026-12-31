<script lang="ts">
import ChatPrivacy from "../../privacy/ChatPrivacy.svelte";
import PrivacySettings from "../../privacy/PrivacySettings.svelte";
import { getAdapter } from "./adapter";
import FixtureBlockedSend from "./FixtureBlockedSend.svelte";

let { field = false }: { field?: boolean } = $props();
const adapter = getAdapter();
const view = $derived(adapter.view);
const restrictions = $derived(view.preferences.in_force);
const options = $derived(
  view.models
    .filter((model) => !restrictions.tee_only || model.level === "tee")
    .map((model) => ({
      model: model.id,
      level: model.level,
      warns: model.level !== "tee" && restrictions.warn_on_switch,
      seen: view.preferences.seen,
      unavailable: model.with_plan,
    })),
);
</script>

{#if field}
  <PrivacySettings {view} onrequest={adapter.request} />
{:else if view.chat}
  <ChatPrivacy
    chat={view.chat.id}
    {options}
    models={view.models}
    value={view.chat.model}
    switching={false}
    {restrictions}
    onchoose={(intent) => adapter.request(view, intent)}
  />
  {#if adapter.blocked === view && restrictions.tee_only}
    <FixtureBlockedSend
      {view}
      onrequest={adapter.request}
      ondismiss={adapter.dismiss}
    />
  {/if}
{/if}
