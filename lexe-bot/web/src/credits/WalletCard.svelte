<script lang="ts">
import { flushSync } from "svelte";
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import ConnectFlow from "./ConnectFlow.svelte";
import {
  BUDGET_HINT,
  type ConnectIntent,
  connectHint,
  disconnectNote,
  flowPanel,
  NWC_WALLETS,
  type NwcOption,
  offersConnect,
  walletLines,
  walletSummary,
} from "./wallet";
import { walletTab } from "./walletTab";

/**
 * The Lightning wallet that lexe.bot charges for the plan and top-ups: the
 * one connected, and the ways to connect one, or a flow connecting one in
 * their place. Shown while wallets are on here, or one is connected.
 */
let {
  credits,
  labelledby,
}: {
  credits: CreditsView;
  /** The id of a heading outside that names the card, which then has none. */
  labelledby?: string;
} = $props();

const id = $props.id();
const wallet = $derived(credits.wallet);
const panel = $derived(credits.connect && flowPanel(credits.connect, credits.offer));
const note = $derived(disconnectNote(credits));
const hint = $derived(connectHint(credits));
/**
 * Whether the browser can hide a text field's characters: then the string's
 * field isn't a password's, which a password manager would offer to keep.
 */
const masks = CSS.supports("-webkit-text-security", "disc");
/** The NWC wallet whose paste shows, until its string is sent. */
let pasting = $state.raw<NwcOption | null>(null);
/** The connection string as typed: it can spend, so it goes as it's sent. */
let uri = $state("");
/** The wallet of the string sent last, whose paste "Try again" shows. */
let pasted: NwcOption | null = null;

// A wallet's page goes to the click's tab once its link comes; the tab
// closes once the flow ends, or if the link is withheld.
$effect(() => {
  if (panel?.kind === "open" && panel.page) walletTab.go(panel.link);
  else if (!panel || panel.kind === "ended" || panel.kind === "withheld") {
    walletTab.drop();
  }
});

/** Starts `intent`'s flow, with the click's tab for a wallet's page. */
function connect(intent: ConnectIntent) {
  const wallet = intent.kind === "connect_nwc" ? intent.wallet : null;
  if (NWC_WALLETS.find((w) => w.id === wallet)?.flow === "page") {
    walletTab.start();
  }
  pasting = null;
  dispatch(intent);
}

/** Runs `wallet` as the picker does: its flow, or its paste. */
function pick(wallet: NwcOption) {
  if (wallet.flow !== "paste") connect({ kind: "connect_nwc", wallet: wallet.id });
  else pasting = pasting === wallet ? null : wallet;
}

/** Sends the pasted string to the core, emptying the field first. */
function paste(e: SubmitEvent, wallet: NwcOption) {
  e.preventDefault();
  const typed = uri.trim();
  uri = "";
  flushSync();
  if (!typed) return;
  pasting = null;
  pasted = wallet;
  dispatch({ kind: "paste_wallet", uri: typed, wallet: wallet.id });
}

/** Tries a flow again: the same one, or its wallet's paste, empty. */
function again(intent: ConnectIntent | "paste") {
  if (intent !== "paste") return connect(intent);
  pasting = pasted ?? NWC_WALLETS[NWC_WALLETS.length - 1];
  dispatch({ kind: "dismiss_connect" });
}
</script>

<section class="card wallet" aria-labelledby={labelledby ?? `${id}-title`}>
  {#if !labelledby}
    <h2 id="{id}-title" class="label">Bitcoin wallet</h2>
  {/if}
  {#if wallet}
    <div class="connected">
      <p class="name">{wallet.name}</p>
      <p class="hint">{walletSummary(wallet)}</p>
    </div>
    {#each walletLines(wallet) as line (line)}<p>{line}</p>{/each}
    <div class="action">
      <button
        type="button"
        class="secondary"
        onclick={() => dispatch({ kind: "disconnect_wallet" })}
      >
        Disconnect
      </button>
      {#if note}<p class="hint">{note}</p>{/if}
    </div>
    <p class="hint">
      This deletes lexe.bot's copy of the connection. Revoke it in your wallet
      too.
    </p>
  {/if}

  {#if panel}
    <ConnectFlow {panel} onagain={again} />
  {:else if offersConnect(credits)}
    <div class={["options", wallet && "again"]}>
      {#if wallet}
        <h3>Connect again</h3>
      {:else}
        <p>Connect a Lightning wallet to let lexe.bot charge it.</p>
      {/if}
      <div class="wallets">
        <button
          type="button"
          class="secondary"
          onclick={() => connect({ kind: "connect_lexe" })}
        >
          Lexe
        </button>
        {#each NWC_WALLETS as option (option.id)}
          <button
            type="button"
            class="secondary"
            aria-expanded={option.flow === "paste" ? pasting === option : undefined}
            onclick={() => pick(option)}
          >
            {option.name}
          </button>
        {/each}
      </div>
      {#if pasting}
        {@const wallet = pasting}
        <form class="paste" onsubmit={(e) => paste(e, wallet)}>
          <p class="hint">
            {wallet.flow === "paste" && wallet.hint}
            {BUDGET_HINT}
          </p>
          <div class="field">
            <label for="{id}-uri">Connection string</label>
            <!-- Hidden as typed, and kept from autofill and password managers. -->
            <input
              id="{id}-uri"
              class="secret"
              type={masks ? "text" : "password"}
              placeholder="nostr+walletconnect://…"
              autocomplete="off"
              autocapitalize="none"
              spellcheck="false"
              data-1p-ignore
              data-lpignore="true"
              data-bwignore
              data-form-type="other"
              aria-describedby="{id}-uri-hint"
              bind:value={uri}
            />
            <p class="hint" id="{id}-uri-hint">
              A connection string lets lexe.bot spend from the wallet. It goes
              to lexe.bot and is not kept on this device.
            </p>
          </div>
          <div>
            <button type="submit" disabled={!uri.trim()}>Connect</button>
          </div>
        </form>
      {/if}
      {#if hint}<p class="hint">{hint}</p>{/if}
    </div>
  {/if}
</section>

<style>
  .wallet p {
    color: var(--text-strong);
  }

  .wallet .hint {
    color: var(--text-muted);
  }

  .name {
    font-weight: var(--fw-label);
  }

  .action {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: center;
    margin-top: var(--space-1);
  }

  .options {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .again {
    margin-top: var(--space-2);
    padding-top: var(--space-4);
    border-top: 1px solid var(--border);
  }

  .again h3 {
    font-size: var(--fs-sm);
  }

  /* As inline boxes, so that their rows balance and center as a text's lines
   * do. Each has half a gap at each side and one below, which the box's own
   * margins take back at its edges. */
  .wallets {
    margin: 0 calc(-1 * var(--space-1)) calc(-1 * var(--space-2));
    font-size: 0;
    text-align: center;
    text-wrap: balance;
  }

  .wallets button {
    margin: 0 var(--space-1) var(--space-2);
  }

  .paste {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .secret {
    -webkit-text-security: disc;
  }
</style>
