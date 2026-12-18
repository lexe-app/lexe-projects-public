<script lang="ts">
import type { ErrorView } from "../../wasm/lexe_bot_wasm.js";
import { navigate } from "../lib/router.svelte";
import { connected } from "../lib/views.svelte";
import { takeToken } from "../reset/token";
import AuthLayout from "../session/AuthLayout.svelte";
import Notice from "../session/Notice.svelte";
import Spinner from "../ui/Spinner.svelte";

/**
 * The page a waiting list mail's link opens: it follows the link at once,
 * which confirms the address's place or takes it off the list, and says
 * how that went.
 */
let { purpose }: { purpose: "confirm" | "leave" } = $props();

const NO_TOKEN =
  "This page opened without the end of its link. Open the link from the " +
  "mail again.";

const TEXT = $derived(
  {
    confirm: {
      following: "Confirming your place",
      done: "You're on the waiting list",
      doneBody: "We'll mail you an invite when there is room.",
      gone: "This link no longer works",
      goneBody:
        "A link to confirm your place works for an hour. Join again for a " +
        "new link.",
      failed: "Couldn't confirm your place",
    },
    leave: {
      following: "Taking you off the list",
      done: "You're off the waiting list",
      doneBody:
        "We've taken your address off the list, and won't mail you again.",
      gone: "You're off the waiting list",
      goneBody: "Your address was already off the list.",
      failed: "Couldn't take you off the list",
    },
  }[purpose],
);

const token = takeToken();
/** How following the link went, once it has, or null while it hasn't. */
let followed = $state.raw<{ error: ErrorView | null } | null>(null);

if (token) follow(token);

async function follow(token: string) {
  followed = null;
  try {
    const client = await connected();
    await (purpose === "confirm"
      ? client.confirmWaitlist(token)
      : client.leaveWaitlist(token));
    followed = { error: null };
  } catch (e) {
    followed = { error: e as ErrorView };
  }
}

const joinAgain = () => navigate("/waitlist");
const home = () => navigate("/");
</script>

{#if !token}
  <Notice
    title="Open the link again"
    body={NO_TOKEN}
    error={null}
    action="Join the waiting list"
    onaction={joinAgain}
  />
{:else if !followed}
  <AuthLayout>
    <p class="following" role="status">
      <Spinner size={14} />
      {TEXT.following}
    </p>
  </AuthLayout>
{:else if !followed.error}
  <Notice
    title={TEXT.done}
    body={TEXT.doneBody}
    error={null}
    action="Go to lexe.bot"
    onaction={home}
  />
{:else if followed.error.kind === "link_gone"}
  <Notice
    title={TEXT.gone}
    body={TEXT.goneBody}
    error={null}
    action={purpose === "confirm" ? "Join again" : "Go to lexe.bot"}
    onaction={purpose === "confirm" ? joinAgain : home}
  />
{:else}
  <Notice
    title={TEXT.failed}
    body="lexe.bot didn't follow the link, so nothing changed."
    error={followed.error}
    action="Try again"
    onaction={() => follow(token)}
  />
{/if}

<style>
  .following {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }
</style>
