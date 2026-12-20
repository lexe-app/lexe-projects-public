<script lang="ts">
import { onMount } from "svelte";
import { ApiError, errorMessage } from "../../lib/api";
import * as credits from "../../lib/credits/api";
import { flowText } from "../../lib/credits/refills";
import Link from "../../lib/Link.svelte";
import { bearer, session } from "../../lib/session.svelte";

// Where the Lexe app sends a phone back after it answers a connect request,
// at `?flow=<id>&response=<answer>`, in whichever browser the phone opens.

const EXPIRED: credits.ConnectFlow = { state: "expired", detail: null };

let flowId = "";
/** How the flow ended, once relayed or read. */
let outcome = $state<credits.ConnectFlow>();
/** Whether to read the flow, which needs the account, once it loads. */
let reading = $state(false);
/** Signed out here, with nothing to relay, so how it went is unknown. */
let unknown = $state(false);
let error = $state("");

onMount(() => {
  const params = new URLSearchParams(location.search);
  flowId = params.get("flow") ?? "";
  // The URL the app opened, if it carries an answer to relay.
  const appUrl = params.has("response") ? location.href : undefined;
  // Keep the answer out of the address bar and history. A reload then reads
  // the flow and doesn't relay it again.
  const query = flowId ? `?flow=${encodeURIComponent(flowId)}` : "";
  history.replaceState(null, "", `/connect/return${query}`);

  if (!flowId) outcome = EXPIRED;
  else if (appUrl) relay(appUrl);
  else reading = true;
});

// Read the flow once the session has loaded.
$effect(() => {
  if (!reading || session.account === undefined) return;
  reading = false;
  if (session.account) read();
  else unknown = true;
});

async function relay(appUrl: string) {
  try {
    outcome = await credits.relayConnect(flowId, appUrl);
  } catch (e) {
    // As when the app opened this page twice: read the flow instead.
    if (e instanceof ApiError && e.status === 400) reading = true;
    else failed(e);
  }
}

async function read() {
  try {
    outcome = await credits.getConnectFlow(await bearer(), flowId);
  } catch (e) {
    failed(e);
  }
}

/** A flow the server no longer has expired. */
function failed(e: unknown) {
  if (e instanceof ApiError && e.status === 404) outcome = EXPIRED;
  else error = errorMessage(e);
}
</script>

<section class="narrow">
  <h1>Connect your Lexe wallet</h1>
  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if outcome?.state === "granted"}
    <p role="status">Your Lexe wallet is connected.</p>
    <p><Link href="/app">See your credits</Link></p>
  {:else if outcome?.state === "pending"}
    <p role="status">The Lexe app hasn't answered yet.</p>
    <p><Link href="/app">Back to your credits</Link></p>
  {:else if outcome}
    <p>{flowText(outcome)}</p>
    <p><Link href="/app">Try again from your credits</Link></p>
  {:else if unknown}
    <p>
      To see whether your wallet connected, go back to lexe.cloud where you
      started.
    </p>
  {:else}
    <p class="muted" role="status">Connecting your wallet…</p>
  {/if}
</section>
