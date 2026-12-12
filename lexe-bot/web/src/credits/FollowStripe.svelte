<script lang="ts">
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { stripeTab } from "./payment";
import { ended, stripeUrl } from "./stripe";

/**
 * Stripe's page for a payment or the portal, for a page that starts them.
 * The page goes to the click's blank tab once its URL comes, or the tab
 * closes if none will.
 */
let { credits }: { credits: CreditsView } = $props();

$effect(() => {
  const url = stripeUrl(credits);
  if (url) stripeTab.go(url);
  else if (ended(credits)) stripeTab.drop();
});
</script>
