<script lang="ts">
import { dispatch } from "../lib/views.svelte";
import QrCode from "../ui/QrCode.svelte";
import Spinner from "../ui/Spinner.svelte";
import type { ConnectIntent, FlowPanel } from "./wallet";
import { walletTab } from "./walletTab";

/**
 * A flow that connects a wallet, in the options' place, as it goes: under
 * way, waiting for the user's approval, or ended without a wallet, which
 * `onagain` tries again.
 */
let {
  panel,
  onagain,
}: {
  panel: FlowPanel;
  onagain: (again: ConnectIntent | "paste") => void;
} = $props();

function close() {
  walletTab.drop();
  dispatch({ kind: "dismiss_connect" });
}

/**
 * Opens a wallet's page in a tab whose return this page listens for; the
 * link opens it here if the browser blocks that.
 */
function openPage(e: MouseEvent, link: string) {
  if (walletTab.openPage(link)) e.preventDefault();
}
</script>

<div class="flow" aria-live="polite">
  {#if panel.kind === "busy"}
    <p class="busy"><Spinner size={14} /> {panel.line}</p>
  {:else if panel.kind === "open"}
    {@const { link, lines, open, page } = panel}
    {#if !page}<QrCode text={link} label="The connection's link" />{/if}
    {#each lines as line (line)}<p>{line}</p>{/each}
    <div class="buttons">
      {#if page}
        <a class="button" href={link} onclick={(e) => openPage(e, link)}>
          {open}
        </a>
      {:else}
        <!-- Lexe's link is a web page, which a tab opens; an app's opens it. -->
        <a
          class="button"
          href={link}
          target={/^https?:/i.test(link) ? "_blank" : undefined}
          rel="noopener noreferrer"
        >
          {open}
        </a>
      {/if}
      <button type="button" class="ghost" onclick={close}>Cancel</button>
    </div>
  {:else if panel.kind === "withheld"}
    <p>{panel.line}</p>
    <div class="buttons">
      <button type="button" class="ghost" onclick={close}>Cancel</button>
    </div>
  {:else}
    {@const again = panel.again}
    {#each panel.lines as line (line)}<p>{line}</p>{/each}
    <div class="buttons">
      {#if again}
        <button
          type="button"
          class="secondary sm"
          onclick={() => onagain(again)}
        >
          Try again
        </button>
      {/if}
      <button type="button" class="ghost sm" onclick={close}>Close</button>
    </div>
  {/if}
</div>

<style>
  .flow {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    align-items: flex-start;
    margin-top: var(--space-1);
  }

  .flow p {
    color: var(--text-strong);
  }

  .busy {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
