<script lang="ts">
import type { ErrorView, LinkView } from "../../wasm/lexe_bot_wasm.js";
import { navigate } from "../lib/router.svelte";
import { connected } from "../lib/views.svelte";
import AuthLayout from "../session/AuthLayout.svelte";
import Notice from "../session/Notice.svelte";
import Spinner from "../ui/Spinner.svelte";
import ResetForm from "./ResetForm.svelte";
import StopRenewal from "./StopRenewal.svelte";
import { takeToken } from "./token";

/**
 * The page a mailed link opens, whichever of the two: it looks at the link,
 * then shows what its purpose is, or that the link is dead.
 */

const NO_TOKEN =
  "This page opened without the end of its link. Open the link from the " +
  "mail again, or ask for a new link.";
// The backend's message lacks the full stop, so the page has its own.
const DEAD =
  "This link has expired or was already used. Each link works once, for " +
  "an hour.";

const token = takeToken();
/** What the link does, once looked at, or why that failed. */
let look = $state.raw<{ link: LinkView } | { error: ErrorView } | null>(null);

if (token) lookAtLink(token);

async function lookAtLink(token: string) {
  look = null;
  try {
    look = { link: await (await connected()).lookAtLink(token) };
  } catch (e) {
    look = { error: e as ErrorView };
  }
}

/** Off to ask for a new link. */
const askAgain = () => navigate("/recover/email");
</script>

{#if !token}
  <Notice
    title="Open the link again"
    body={NO_TOKEN}
    error={null}
    action="Ask for a new link"
    onaction={askAgain}
  />
{:else if !look}
  <AuthLayout>
    <p class="checking" role="status">
      <Spinner size={14} /> Checking the link
    </p>
  </AuthLayout>
{:else if "error" in look && look.error.kind === "link_gone"}
  <Notice
    title="This link no longer works"
    body={DEAD}
    error={null}
    action="Ask for a new link"
    onaction={askAgain}
  />
{:else if "error" in look}
  <Notice
    title="Couldn't check the link"
    body="lexe.bot has to check the link before the link can be used."
    error={look.error}
    action="Try again"
    onaction={() => lookAtLink(token)}
  />
{:else if look.link.purpose === "reset"}
  <ResetForm {token} link={look.link} ongone={(error) => (look = { error })} />
{:else}
  <StopRenewal
    {token}
    link={look.link}
    ongone={(error) => (look = { error })}
  />
{/if}

<style>
  .checking {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }
</style>
