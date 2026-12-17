<script lang="ts">
import Icon from "../ui/Icon.svelte";
import QrCode from "../ui/QrCode.svelte";
import Spinner from "../ui/Spinner.svelte";
import FakeWallet from "./FakeWallet.svelte";
import { expiryLine, type FlowHow, type FlowPanel } from "./wallet";
import { walletTab } from "./walletTab";

/**
 * A flow that connects a wallet, in the options' place, as it goes: under
 * way, waiting for the user's approval, or ended without a wallet, which
 * `onagain` tries again. "Cancel" and "Close" end it by `ondismiss`.
 */
let {
  panel,
  onagain,
  ondismiss,
}: {
  panel: FlowPanel;
  onagain: (again: FlowHow | "paste") => void;
  ondismiss: () => void;
} = $props();

/** The time, kept while a flow waits, for how long it has left. */
let now = $state(Date.now());
$effect(() => {
  if (panel.kind !== "open") return;
  now = Date.now();
  const timer = setInterval(() => {
    now = Date.now();
  }, 1000);
  return () => clearInterval(timer);
});

/**
 * Opens a wallet's page in a tab whose return this page listens for; the
 * link opens it here if the browser blocks that.
 */
function openPage(e: MouseEvent, link: string) {
  if (walletTab.openPage(link)) e.preventDefault();
}
</script>

<div
  class={[
    "flow",
    panel.kind === "open" && "open",
    (panel.kind === "ended" || panel.kind === "withheld") && "ended",
  ]}
  aria-live="polite"
>
  {#if panel.kind === "busy"}
    <p class="busy"><Spinner size={14} /> {panel.line}</p>
  {:else if panel.kind === "open"}
    {@const { link, ask, grants, open, page } = panel}
    <div class="head">
      <p class="ask">{ask}</p>
      <!-- Not read out as it counts down. -->
      <p class="hint" aria-live="off">{expiryLine(panel, now)}</p>
    </div>
    <!-- Two ways to the same approval: scan the link, or follow it here. -->
    <div class="ways">
      {#if !page}
        <QrCode text={link} label="The connection's link" />
        <p class="hint">or</p>
      {/if}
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
    </div>
    <div class="grants">
      <p class="ask">Once you approve…</p>
      <ul>
        {#each grants as line (line)}
          <li><Icon name="check" size={16} /> {line}</li>
        {/each}
      </ul>
    </div>
    <button type="button" class="ghost" onclick={ondismiss}>Cancel</button>
    <FakeWallet waits="connection" />
  {:else if panel.kind === "withheld"}
    <p>{panel.line}</p>
    <div class="buttons">
      <button type="button" class="ghost" onclick={ondismiss}>Cancel</button>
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
      <button type="button" class="ghost sm" onclick={ondismiss}>Close</button>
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

  .flow .hint {
    color: var(--text-muted);
  }

  .open {
    gap: var(--space-3);
    align-items: center;
  }

  /* Its words, then its buttons, as far apart as the words are from what is
     over them. */
  .ended {
    gap: var(--space-6);
    margin-top: 0;
  }

  .head {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    align-items: center;
  }

  .ways {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    align-items: center;
  }

  .ask {
    font-weight: var(--fw-label);
  }

  .head > .ask {
    text-align: center;
    text-wrap: balance;
  }

  .grants {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: 100%;
    margin-top: var(--space-2);
    padding-top: var(--space-4);
    padding-bottom: var(--space-2);
    border-top: 1px solid var(--border);
  }

  .grants ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .grants li {
    display: flex;
    gap: var(--space-3);
    color: var(--text-strong);
  }

  /* On its line's first row, if the line wraps. */
  .grants li :global(svg) {
    flex: none;
    margin-top: 0.3rem;
    color: var(--ok-text);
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
