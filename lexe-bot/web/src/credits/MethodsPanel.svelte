<script lang="ts">
import type { CreditsView, WalletView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import { keepFocus } from "../ui/refocus.svelte";
import Spinner from "../ui/Spinner.svelte";
import Chooser from "./Chooser.svelte";
import {
  chooserRows,
  disconnectConfirm,
  type Method,
  methodsOf,
  noMethodsLine,
  uses,
} from "./methods";
import PaymentPanel from "./PaymentPanel.svelte";
import { pay } from "./payment";
import {
  close,
  connectWallet,
  dismissFlow,
  dismissPayment,
  flowIn,
  isOpen,
  places,
  startPayment,
} from "./places.svelte";
import WalletConnect from "./WalletConnect.svelte";
import { againHow, connectHint, walletLines, walletSummary } from "./wallet";

/**
 * The payment methods: each card or wallet, what it pays for, and a way to
 * disconnect or manage it, or to connect it again; then a way to add one.
 */
let { credits }: { credits: CreditsView } = $props();

const id = $props.id();
const methods = $derived(methodsOf(credits));
const adding = $derived(isOpen("add", credits));
/** Whether there is a way to add one; without, none shows. */
const canAdd = $derived(chooserRows(credits, { only: "new" }).length > 0);
const removing = $derived(
  credits.changing?.kind === "remove_wallet" ? credits.changing.id : null,
);
/** The wallet whose pasted string connects it again, as its row asks. */
let pasting = $state<number | null>(null);
/** The row acted on last, whose button takes focus back, or "Add". */
let actedOn: number | "add" | null = null;
/** "Add" was clicked, so that its chooser takes focus. */
let opened = $state(false);
let section = $state<HTMLElement>();
let list = $state<HTMLElement>();
let addButton = $state<HTMLButtonElement>();

// Focus that went with what changed goes to what shows under the row acted
// on, or to its first button, or the next row's in its place, or else to
// "Add"; an open chooser keeps it.
keepFocus(
  (focused) => !!section?.contains(focused),
  () => [credits, adding, pasting],
  () => {
    if (actedOn === "add") return adding ? null : addButton;
    const rows = list?.querySelectorAll(".method") ?? [];
    const row = actedOn === null ? null : rows[Math.min(actedOn, rows.length - 1)];
    const under = row?.querySelector<HTMLElement>(".under");
    const control = "a[href], button";
    if (under) return under.querySelector<HTMLElement>(control) ?? under;
    return row?.querySelector<HTMLElement>(".actions button") ?? addButton;
  },
);

// A wallet connected again by a pasted string needs no paste any more.
$effect(() => {
  if (credits.connect?.state.kind === "connected") pasting = null;
});

/** Where wallet `id`'s flow shows: under its row. */
const placeOf = (id: number) => `wallet:${id}` as const;

/** A wallet's lines under its name, as the wallet card said them. */
function lines(wallet: WalletView) {
  // What stops it paying reads as a warning; when it ends doesn't.
  const ends = wallet.expires_at !== null && wallet.standing.kind !== "expired";
  const warns = wallet.standing.kind !== "ready";
  return {
    summary: walletSummary(wallet)
      .split(" · ")
      .map((part, i, all) => (i < all.length - 1 ? `${part} ·` : part)),
    lines: walletLines(wallet).map((line, i) => ({
      line,
      warn: warns && !(ends && i === 0),
    })),
  };
}

/**
 * Whether "Connect again" shows: the wallet's connection was revoked or
 * ended, which a new one mends; a failed charge isn't the connection's.
 */
function connectsAgain({ standing }: WalletView): boolean {
  return (
    credits.can.connect_wallet &&
    (standing.kind === "revoked" || standing.kind === "expired")
  );
}

/** Disconnects `method` once confirmed, saying first if the plan then ends. */
async function disconnect(method: Method, at: number) {
  const wallet = method.wallet;
  if (!wallet) return;
  const ok = await confirmDialog({
    ...disconnectConfirm(credits, method),
    confirmLabel: "Disconnect",
  });
  if (!ok) return;
  actedOn = at;
  if (flowIn(placeOf(wallet.id), credits) || pasting === wallet.id) {
    closeAgain();
  }
  dispatch({ kind: "remove_wallet", id: wallet.id });
}

/** "Connect again": a flow's wallet starts it; a pasted one's asks for it. */
function startAgain(wallet: WalletView, at: number) {
  actedOn = at;
  const how = againHow(wallet);
  if (how === "paste") pasting = wallet.id;
  else connectWallet(placeOf(wallet.id), how, wallet.id);
}

function closeAgain() {
  pasting = null;
  dismissFlow();
}

/**
 * Ends the flow under a row: a pasted wallet's goes back to its wallets, as
 * its "Try again" asks; a flow's wallet's closes.
 */
function dismissAgain(wallet: WalletView) {
  if (pasting === wallet.id) dismissFlow();
  else closeAgain();
}

/** Stripe's page for the card, under its row. */
function manage(at: number) {
  actedOn = at;
  pay({ kind: "open_portal" }, credits);
}

function add() {
  actedOn = "add";
  opened = true;
  places.open.add("add");
}
</script>

<section class="card methods" aria-labelledby="{id}-title" bind:this={section}>
  <h2 id="{id}-title" class="label">Payment methods</h2>

  {#if methods.length}
    <ul class="list" bind:this={list}>
      {#each methods as method, at (method.key)}
        {@const wallet = method.wallet}
        {@const flow = wallet && flowIn(placeOf(wallet.id), credits)}
        {@const connecting = !!wallet && (!!flow || pasting === wallet.id)}
        {@const busy = !!wallet && removing === wallet.id}
        <li class={["method", !wallet && "card-row"]}>
          <Icon name={wallet ? "wallet" : "card"} size={20} />
          <div class="text">
            <p class="name">
              <span>{method.name}</span>
              {#each uses(credits, method) as use (use)}
                <span class="pill">{use}</span>
              {/each}
            </p>
            {#if wallet}
              {@const said = lines(wallet)}
              <!-- Each half whole, its dot by the first, where it breaks. -->
              <p class="line">
                {#each said.summary as part, i (i)}
                  {#if i}{" "}{/if}<span class="part">{part}</span>
                {/each}
              </p>
              {#each said.lines as { line, warn } (line)}
                <p class={["line", warn && "why"]}>{line}</p>
              {/each}
            {:else}
              <p class="line">Card, through Stripe</p>
            {/if}
          </div>
          <div class="actions">
            {#if wallet}
              {#if connectsAgain(wallet) && !connecting}
                <button
                  type="button"
                  class="secondary sm"
                  aria-disabled={busy}
                  onclick={() => !busy && startAgain(wallet, at)}
                >
                  Connect again
                </button>
              {/if}
              <button
                type="button"
                class="ghost sm"
                aria-disabled={busy}
                onclick={() => !busy && disconnect(method, at)}
              >
                {#if busy}<Spinner size={12} />{/if}
                Disconnect
              </button>
            {:else if !credits.portal}
              <button
                type="button"
                class="ghost sm"
                onclick={() => manage(at)}
              >
                Manage on Stripe
              </button>
            {/if}
          </div>
          {#if !wallet && credits.portal}
            <div class="under portal" tabindex="-1">
              <PaymentPanel
                portal={credits.portal}
                ondismiss={dismissPayment}
                onagain={() => manage(at)}
              />
            </div>
          {/if}
          {#if wallet && connecting}
            <div class="under" tabindex="-1">
              <WalletConnect
                panel={flow}
                hint={connectHint(credits)}
                onconnect={(how) =>
                  connectWallet(placeOf(wallet.id), how, wallet.id)}
                onpaste={(uri, nwc) =>
                  connectWallet(
                    placeOf(wallet.id),
                    { kind: "pasted", uri, wallet: nwc },
                    wallet.id,
                  )}
                ondismiss={() => dismissAgain(wallet)}
              />
              {#if !flow}
                <div class="close">
                  <button type="button" class="ghost sm" onclick={closeAgain}>
                    Cancel
                  </button>
                </div>
              {/if}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {:else}
    <p class="none">{noMethodsLine(credits)}</p>
  {/if}

  {#if adding}
    <div class="adding">
      <Chooser
        {credits}
        place="add"
        legend="Add a payment method"
        legendAs="hidden"
        only="new"
        picked={null}
        label={() => "Continue to Stripe"}
        focus={opened}
        act={() => startPayment("add", { kind: "add_card" }, credits)}
        oncancel={() => close("add", credits)}
      />
    </div>
  {:else if canAdd}
    <div class="add">
      <button
        type="button"
        class="secondary"
        bind:this={addButton}
        onclick={add}
      >
        <Icon name="plus" size={16} /> Add a payment method
      </button>
    </div>
  {/if}
</section>

<style>
  .list {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* Its icon, its words, and its buttons on the right, or under the words
   * on a phone; a rule under each, the last's over the way to add one. */
  .method {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: var(--space-2) var(--space-3);
    align-items: start;
    padding: var(--space-3) 0;
    border-bottom: 1px solid var(--border);
  }

  .method > :global(svg) {
    margin-top: 0.125rem;
    color: var(--text-muted);
  }

  .text {
    display: flex;
    flex-direction: column;
    gap: 0.125rem;
    min-width: 0;
  }

  .name {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-2);
    align-items: center;
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .line {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-wrap: pretty;
  }

  .part {
    white-space: nowrap;
  }

  .line.why {
    color: var(--warn-text);
  }

  .actions {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    justify-content: flex-end;
  }

  /* Its words by the edge, as a bordered button's border is. */
  .actions .ghost:last-child {
    margin-right: calc(-1 * var(--space-3));
  }

  /* Under its row, across it: a wallet's flow, or Stripe's page. */
  .under {
    grid-column: 1 / -1;
    padding: var(--space-2) 0 var(--space-1);
  }

  /* Focused only to keep focus as what held it goes. */
  .under {
    outline: none;
  }

  /* Stripe's page, by the card's name. */
  .under.portal {
    grid-column: 2 / -1;
  }

  /* Its words by the edge, as a ghost button's alone are. */
  .close {
    margin-top: var(--space-2);
    margin-left: calc(-1 * var(--space-3));
  }

  .methods .none {
    color: var(--text-2);
  }

  .add,
  .adding {
    margin-top: var(--space-2);
  }

  @media (max-width: 639px) {
    .method {
      row-gap: var(--space-1);
    }

    .actions {
      grid-column: 2;
      justify-content: flex-start;
    }

    .actions .ghost:last-child {
      margin-right: 0;
    }

    .actions .ghost:first-child {
      margin-left: calc(-1 * var(--space-3));
    }
  }
</style>
