<script lang="ts">
import type { Snippet } from "svelte";
import { newBot } from "../bots/newBot.svelte";
import { freeLimitReason, needsPlan, standing } from "../credits/out";
import { now } from "../lib/clock.svelte";
import { navigate } from "../lib/router.svelte";
import { dispatch, views } from "../lib/views.svelte";

/**
 * Entries for testing lexe.bot, which five clicks on Settings' version line
 * open. Each acts on this device and the account's own log alone.
 */
let {
  menuButton,
}: {
  /** The drawer's button, on a phone. */
  menuButton?: Snippet;
} = $props();

/** Don't leave a replay pending behind a notice in place of the chat. */
const blocked = $derived.by(() => {
  const home = views.homes.find((h) => h.selected);
  const credits = views.credits;
  if (home?.state.kind === "halted") return home.state.halt.title;
  if (needsPlan(standing(credits))) {
    return credits?.why_out_message ?? "You need a plan to start a chat.";
  }
  if (
    !home ||
    !credits ||
    home.new_chat.kind === "waiting" ||
    (views.session?.kind === "ready" && views.session.account.sync.first_sync)
  ) {
    return "Waiting for your account…";
  }
  return freeLimitReason(credits, home.kind, now());
});

/** Shows the opening on a new chat, in a free account's words if `free`. */
function showOpening(free: boolean) {
  if (blocked) return;
  newBot.bot = null;
  dispatch({ kind: "show_opening", free });
  navigate("/");
}
</script>

<div class="debug">
  <header class="debug-head">
    {@render menuButton?.()}
    <h1>Debug</h1>
  </header>

  <div class="entries">
    <p>
      This uses your real account and connections. If you've already had a
      chat, connecting mail here won't start an inbox review.
    </p>
    {#if blocked}
      <div class="callout warn" role="status">{blocked}</div>
    {/if}
    <button
      type="button"
      class="secondary"
      disabled={!!blocked}
      onclick={() => showOpening(false)}
    >
      Show the first chat again
    </button>
    <button
      type="button"
      class="secondary"
      disabled={!!blocked}
      onclick={() => showOpening(true)}
    >
      Show it as a free account
    </button>
  </div>
</div>

<style>
  .debug {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow-y: auto;
  }

  .debug-head {
    display: flex;
    flex: none;
    gap: var(--space-2);
    align-items: center;
    height: 3.5rem;
    padding: 0 var(--space-5);
  }

  .debug-head h1 {
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .entries {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    align-items: flex-start;
    width: 100%;
    max-width: 40rem;
    margin: 0 auto;
    padding: var(--space-4) var(--gutter) var(--space-12);
  }
</style>
