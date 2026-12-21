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
 * The agent offers to connect a service to the chat's home, or to sign in
 * to a connector again: why, in the agent's words, and what the agent
 * reaches through it; "Not now", and Continue, whose step before the
 * sign-in starts the home's flow; then how the offer ended.
 */
let { chat, content }: { chat: string; content: ConnectorOffer } = $props();

const id = $props.id();
const home = $derived(views.homes.find((h) => h.id === content.home));
const can = $derived(connectable(home));
</script>

<OfferFrame
  {chat}
  call={content.call}
  home={content.home}
  offer={content.state}
  icon="plug"
  title={connectTitle(content.name, content.target)}
  reasons={[content.why]}
  does={serviceDoes(content)}
>
  {#snippet buttons(open)}
    {#if can?.kind !== "unavailable"}
      <button
        type="button"
        id="{id}-continue"
        class="sm"
        onclick={() => open(offerStep(content, `${id}-continue`))}
      >
        Continue
      </button>
    {/if}
  {/snippet}
</OfferFrame>
