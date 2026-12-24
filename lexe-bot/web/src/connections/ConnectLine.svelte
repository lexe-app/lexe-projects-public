<script lang="ts">
import { flushSync, tick } from "svelte";
import type { DrawnOpening, Grant, HomeView } from "../../wasm/lexe_bot_wasm.js";
import { signInOwner } from "../lib/views.svelte";
import Spinner from "../ui/Spinner.svelte";
import ConnectSteps from "./ConnectSteps.svelte";
import { connectable, flowPanel } from "./connections";
import HomeFlow from "./HomeFlow.svelte";
import type { FirstChat } from "./signIn";

/**
 * The opening's quiet line, `line`, which connects mail to `home`. Pressed,
 * it gives way to the steps, at each provider that connects mail, for mail
 * alone, once what the home can connect is known; once mail is connected,
 * the client starts the account's first chat. A flow already running on the
 * home shows in its place.
 */
let { home, line, picks, opening, onlost }: {
  home: HomeView;
  line: string | null;
  /** Focus the opening if the panel and invitation both disappear. */
  onlost: () => void;
  /** What the composer has picked for the first chat. */
  picks?: Omit<FirstChat, "opening">;
  opening: DrawnOpening;
} = $props();

const MAIL: Grant[] = ["mail"];

const can = $derived(connectable(home));
const providers = $derived(
  can?.kind === "ready"
    ? can.providers
        .filter((p) => p.grants.includes("mail"))
        .map((p) => ({ ...p, grants: MAIL }))
    : [],
);
const running = $derived(flowPanel(home.connect.flow).kind !== "choices");
/** Only pressing this opening's invitation offers a first chat. */
let open = $state(false);
const owner = signInOwner(() => home.id);
$effect.pre(() => {
  owner();
  open = false;
});
const showing = $derived(running || (!!line && open));
let panel = $state<HTMLElement>();
let invitation = $state<HTMLButtonElement>();

function focusPanel() {
  const target = running ? ".status" : "section, .waits, .reason";
  panel?.querySelector<HTMLElement>(target)?.focus();
}

function press() {
  open = true;
  flushSync();
  focusPanel();
}

// A flow started elsewhere can end here with focus still on Cancel.
// Follow focus only when the disappearing panel or wait held it.
$effect.pre(() => {
  if (!line) open = false;
  if (showing && !can && !running) return;
  const leaving = showing ? panel?.querySelector(".waits") : panel;
  if (!leaving?.contains(document.activeElement)) return;
  void tick().then(() => {
    if (document.activeElement !== document.body) return;
    if (showing) focusPanel();
    else if (invitation) invitation.focus();
    else onlost();
  });
});
</script>

{#if showing}
  <div class="steps" bind:this={panel}>
    <HomeFlow home={home.id} flow={home.connect.flow}>
      {#snippet choices(focus)}
        {#if can?.kind === "unavailable"}
          <p class="muted reason" tabindex="-1">{can.why}</p>
        {:else if !can}
          <p class="waits" aria-busy="true" tabindex="-1">
            <Spinner size={14} /> Checking what you can connect…
          </p>
        {:else}
          <ConnectSteps home={home.id} {providers} firstChat={{ opening, ...picks }} onstart={focus} />
        {/if}
      {/snippet}
    </HomeFlow>
  </div>
{:else if line}
  <button type="button" class="link line" bind:this={invitation} onclick={press}>{line}</button>
{/if}

<style>
  .steps {
    max-width: 32rem;
    margin-top: var(--space-2);
  }

  .waits {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .waits:focus {
    outline: none;
  }

  /* Quiet: grey, and lighter than the tasks above it. */
  .line {
    align-self: flex-start;
    margin-top: var(--space-1);
    color: var(--text-muted);
    font-weight: normal;
    text-align: left;
    white-space: normal;
  }
</style>
