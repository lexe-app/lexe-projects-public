<script lang="ts">
import { views } from "../lib/views.svelte";
import { connectable } from "./connections";
import {
  type ConnectorOffer,
  connectTitle,
  offerStep,
  serviceDoes,
} from "./connectors";
import OfferFrame from "./OfferFrame.svelte";

/**
 * The agent offers to connect an account or to sign in to a connector
 * again: why, in the agent's words, and what the agent
 * reaches through it; "Not now", and Continue, whose step before the
 * sign-in starts the home's flow; then how the offer ended.
 */
let { chat, content }: { chat: string; content: ConnectorOffer } = $props();

const id = $props.id();
const home = $derived(views.homes.find((h) => h.id === content.home));
const can = $derived(connectable(home));
const step = $derived(offerStep(content, `${id}-continue`));
</script>

<OfferFrame
  {chat}
  call={content.call}
  home={content.home}
  offer={content.state}
  icon="plug"
  title={connectTitle(content.name, content.target)}
  reasons={[content.why]}
  does={serviceDoes(step, home, views.settings)}
>
  {#snippet buttons(open)}
    {#if can?.kind !== "unavailable"}
      <button
        type="button"
        id="{id}-continue"
        class="sm"
        onclick={() => open(step)}
      >
        Continue
      </button>
    {/if}
  {/snippet}
</OfferFrame>
