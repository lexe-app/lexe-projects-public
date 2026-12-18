<script lang="ts">
import { flushSync, type Snippet } from "svelte";
import type { NwcWallet } from "../../wasm/lexe_bot_wasm.js";
import ConnectFlow from "./ConnectFlow.svelte";
import {
  type FlowHow,
  type FlowPanel,
  NWC_WALLETS,
  type NwcOption,
} from "./wallet";

/**
 * Connecting a wallet: a button for each wallet, and a pasted string's form
 * for a wallet that makes one; or a flow under way in their place. What it
 * starts, sends and ends goes to the caller, whose flow `panel` shows.
 */
let {
  panel,
  hint = null,
  lead,
  onconnect,
  onpaste,
  ondismiss,
}: {
  /** The flow under way, if any. */
  panel: FlowPanel | null;
  /** A line under the wallets. */
  hint?: string | null;
  /** What shows above the wallets. */
  lead?: Snippet;
  /** Starts a wallet's flow. */
  onconnect: (how: FlowHow) => void;
  /** Sends the string pasted for `wallet`, which it then forgets. */
  onpaste: (uri: string, wallet: NwcWallet) => void;
  /** Ends the flow shown. */
  ondismiss: () => void;
} = $props();

const id = $props.id();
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

function connect(how: FlowHow) {
  pasting = null;
  onconnect(how);
}

/** Runs `wallet` as the picker does: its flow, or its paste. */
function pick(wallet: NwcOption) {
  if (wallet.flow !== "paste") connect({ kind: "nwc", wallet: wallet.id });
  else pasting = pasting === wallet ? null : wallet;
}

/** Sends the pasted string, emptying the field first. */
function paste(e: SubmitEvent, wallet: NwcOption) {
  e.preventDefault();
  const typed = uri.trim();
  uri = "";
  flushSync();
  if (!typed) return;
  pasting = null;
  pasted = wallet;
  onpaste(typed, wallet.id);
}

/** Tries a flow again: the same one, or its wallet's paste, empty. */
function again(how: FlowHow | "paste") {
  if (how !== "paste") return connect(how);
  pasting = pasted ?? NWC_WALLETS[NWC_WALLETS.length - 1];
  ondismiss();
}
</script>

{#if panel}
  <ConnectFlow {panel} onagain={again} {ondismiss} />
{:else}
  <div class="options">
    {@render lead?.()}
    <div class="wallets">
      <button
        type="button"
        class="secondary"
        onclick={() => connect({ kind: "lexe" })}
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
        <p class="hint">{wallet.flow === "paste" && wallet.hint}</p>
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
            A connection string lets lexe.bot spend from the wallet. The string
            goes to lexe.bot and is not kept on this device.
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

<style>
  .options {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .options p {
    color: var(--text-strong);
  }

  .options .hint {
    color: var(--text-muted);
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
