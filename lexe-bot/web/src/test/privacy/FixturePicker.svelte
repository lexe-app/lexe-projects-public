<script lang="ts">
import ChatPrivacy from "../../privacy/ChatPrivacy.svelte";
import PrivacySettings from "../../privacy/PrivacySettings.svelte";
import { getAdapter } from "./adapter";

let { field = false }: { field?: boolean } = $props();
const adapter = getAdapter();
</script>

{#if field}
  <PrivacySettings view={adapter.view} onrequest={adapter.request} />
{:else if adapter.view.chat}
  <ChatPrivacy
    view={adapter.view}
    blocked={adapter.blocked}
    onrequest={adapter.request}
    ondismiss={adapter.dismiss}
  />
{/if}
