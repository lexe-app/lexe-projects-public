<script lang="ts">
import type { BlockContent } from "../../wasm/lexe_bot_wasm.js";
import { views } from "../lib/views.svelte";
import { connectable, OFFERS, offerLine, providerName } from "./connections";
import OfferFrame from "./OfferFrame.svelte";

/**
 * The agent offers to connect the user's mail or calendar to the chat's
 * home: why, in the agent's words, and what it adds to an account connected
 * already; "Not now", and a button per provider, whose step before the
 * sign-in starts the home's flow; then how the offer ended. An offer that
 * names a provider shows that one's button alone.
 */
let {
  chat,
  content,
}: {
  chat: string;
  content: Extract<BlockContent, { kind: "offer" }>;
} = $props();

const id = $props.id();
const offer = $derived(OFFERS[content.grant]);
const home = $derived(views.homes.find((h) => h.id === content.home));
const can = $derived(connectable(home));
const providers = $derived(
  can?.kind === "ready"
    ? can.providers
        .filter(
          ({ provider, grants }) =>
            grants.includes(content.grant) &&
            (!content.provider || provider === content.provider),
        )
        .map((p) => p.provider)
    : [],
);
</script>

<OfferFrame
  {chat}
  call={content.call}
  home={content.home}
  offer={content.state}
  icon={offer.icon}
  title={offer.title}
  reasons={[content.why, content.adds]}
  does={offerLine(content.grant, views.settings)}
>
  {#snippet buttons(open)}
    {#each providers as provider (provider)}
      <button
        type="button"
        id="{id}-{provider}"
        class="sm"
        onclick={() =>
          open({
            kind: "provider",
            provider,
            grants: [content.grant],
            again: null,
            opener: `${id}-${provider}`,
          })}
      >
        Continue with {providerName(provider)}
      </button>
    {/each}
  {/snippet}
</OfferFrame>
