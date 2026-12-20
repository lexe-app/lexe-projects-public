<script lang="ts">
import { ApiError, errorMessage } from "../api";
import { clock } from "../format";
import { bearer } from "../session.svelte";
import * as credits from "./api";
import { parseUsd, usd } from "./money";
import QrCode from "./QrCode.svelte";
import { flowText, isMobileOs, refillRule } from "./refills";

/**
 * Connects a Lexe wallet to refill credit to a target: the Lexe app approves
 * a request for a monthly spending limit, or, with fake money, a fake wallet
 * connects by name. Calls `onconnected` once it is connected.
 */
let {
  fake,
  targetCents = credits.DEFAULT_TARGET_CENTS,
  onconnected,
  oncancel,
}: {
  fake: boolean;
  targetCents?: number;
  onconnected: () => void;
  oncancel?: () => void;
} = $props();

/** How often it asks whether the app approved. */
const POLL_MS = 2000;
/** How long the app has to approve, per the backend. */
const FLOW_SECS = 10 * 60;

/**
 * On a phone or tablet the Lexe app is likely on it: lead with the link,
 * and have the app bring its user back to `/connect/return`.
 */
const mobile = isMobileOs();

/** Fake money leads with a fake wallet, which connects at once. */
let way = $derived<"fake" | "lexe">(fake ? "fake" : "lexe");
let name = $state("Fake wallet");
let target = $derived(String(targetCents / 100));
let budget = $state(String(credits.DEFAULT_BUDGET_USD));
/** The flow the Lexe app is asked to approve, and when it expires. */
let flow = $state<credits.ConnectStarted & { expiresAt: number }>();
/** How the flow ended, unless the app approved it. */
let outcome = $state<credits.ConnectFlow>();
let busy = $state(false);
let copied = $state(false);
let error = $state("");
let now = $state(Date.now() / 1000);

const cents = $derived(parseUsd(target));
const targetOk = $derived(
  cents !== undefined &&
    cents >= credits.MIN_TARGET_CENTS &&
    cents <= credits.MAX_TARGET_CENTS,
);
const budgetCents = $derived(parseUsd(budget));
/** The limit must be whole dollars, in range, and cover one refill. */
const budgetOk = $derived(
  budgetCents !== undefined &&
    budgetCents % 100 === 0 &&
    budgetCents >= credits.MIN_BUDGET_USD * 100 &&
    budgetCents <= credits.MAX_BUDGET_USD * 100 &&
    (cents === undefined || budgetCents >= cents),
);
/** Fake money asks the app for no limit, so the form has none. */
const valid = $derived(targetOk && (fake || budgetOk));
const left = $derived(Math.max(0, Math.round((flow?.expiresAt ?? 0) - now)));

async function connect(e: SubmitEvent) {
  e.preventDefault();
  if (!valid || busy || cents === undefined) return;
  busy = true;
  error = "";
  try {
    const token = await bearer();
    if (way === "fake") {
      await credits.connectFake(token, name.trim(), cents);
      onconnected();
      return;
    }
    // With fake money the limit isn't asked, but must still cover a refill.
    const budgetUsd = fake
      ? Math.max(credits.DEFAULT_BUDGET_USD, Math.ceil(cents / 100))
      : budgetCents! / 100;
    const delivery = mobile ? "redirect" : "post";
    const started = await credits.startConnect(token, delivery, budgetUsd, cents);
    flow = { ...started, expiresAt: Date.now() / 1000 + FLOW_SECS };
    outcome = undefined;
  } catch (e) {
    error = errorMessage(e);
  } finally {
    busy = false;
  }
}

/** Back to the form, for another try. */
function reset() {
  flow = undefined;
  outcome = undefined;
  copied = false;
}

// Ask until the app answers or the flow expires.
$effect(() => {
  const id = flow?.flow_id;
  if (!id || outcome) return;
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const poll = async () => {
    let next: credits.ConnectFlow | undefined;
    try {
      next = await credits.getConnectFlow(await bearer(), id);
    } catch (e) {
      // A flow the server no longer has expired; else ride out a failed
      // check, as the next may work.
      if (e instanceof ApiError && e.status === 404) {
        next = { state: "expired", detail: null };
      }
    }
    if (stopped) return;
    if (next?.state === "granted") onconnected();
    else if (next && next.state !== "pending") outcome = next;
    else timer = setTimeout(poll, POLL_MS);
  };
  timer = setTimeout(poll, POLL_MS);
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
});

// Count down while the app may approve.
$effect(() => {
  if (!flow || outcome) return;
  const timer = setInterval(() => (now = Date.now() / 1000), 1000);
  return () => clearInterval(timer);
});

async function copy(link: string) {
  await navigator.clipboard.writeText(link);
  copied = true;
}
</script>

{#snippet waiting()}
  <p class="muted small" role="status">
    {mobile ? "Open the Lexe app" : "Scan the code with the Lexe app"}, then
    approve lexe.cloud. Expires in {clock(left)}
  </p>
  {#if flow?.monthly_budget_usd}
    <!-- A Lexe app older than 0.10.13 refuses a request with a budget as
         an unrecognized code. -->
    <p class="muted small">
      We ask for a spending limit of {usd(flow.monthly_budget_usd * 100)} a
      month, which you can change or remove when you approve. If the Lexe app
      can't read the request, update it and try again.
    </p>
  {:else}
    <p class="muted small">
      Payments here are fake, so your wallet is asked only to identify itself,
      and nothing is paid from it.
    </p>
  {/if}
{/snippet}

{#if outcome}
  <p>{flowText(outcome)}</p>
  <div class="actions">
    <button type="button" onclick={reset}>Try again</button>
    {#if oncancel}
      <button type="button" class="secondary" onclick={oncancel}>Cancel</button>
    {/if}
  </div>
{:else if flow && mobile}
  <!-- Same tab: the app returns to /connect/return, so this page needn't
       survive, and a plain tap best opens the app. -->
  {@const link = flow.connection_string}
  <div class="actions">
    <a class="button" href={link}>Open in Lexe</a>
    <button type="button" class="secondary" onclick={reset}>Cancel</button>
  </div>
  {@render waiting()}
  <details>
    <summary>Use another device</summary>
    <QrCode text={link} />
    <div class="actions">
      <button type="button" class="secondary" onclick={() => copy(link)}
        >{copied ? "Copied" : "Copy link"}</button
      >
    </div>
  </details>
{:else if flow}
  {@const link = flow.connection_string}
  <div class="qr"><QrCode text={link} /></div>
  <div class="actions">
    <a class="button" href={link} target="_blank" rel="noopener noreferrer"
      >Open in Lexe</a
    >
    <button type="button" class="secondary" onclick={() => copy(link)}
      >{copied ? "Copied" : "Copy link"}</button
    >
    <button type="button" class="secondary" onclick={reset}>Cancel</button>
  </div>
  {@render waiting()}
{:else}
  <form class="connect" onsubmit={connect}>
    {#if fake}
      <fieldset>
        <legend>Wallet</legend>
        <label class="way">
          <input type="radio" name="way" value="fake" bind:group={way} />
          <span>
            <strong>Fake wallet</strong>
            <span class="muted small">Connects at once, and pays fake money</span>
          </span>
        </label>
        <label class="way">
          <input type="radio" name="way" value="lexe" bind:group={way} />
          <span>
            <strong>Lexe wallet</strong>
            <span class="muted small">
              The Lexe app approves, and pays nothing here
            </span>
          </span>
        </label>
      </fieldset>
    {/if}

    {#if way === "fake"}
      <label>
        Name
        <input
          type="text"
          autocomplete="off"
          spellcheck="false"
          required
          bind:value={name}
        />
      </label>
      <p class="hint muted small">
        Names starting with <code>revoked</code>, <code>empty</code> or
        <code>overbudget</code> misbehave.
      </p>
    {/if}

    <label>
      Target, in dollars
      <input
        type="text"
        inputmode="decimal"
        bind:value={target}
        aria-invalid={!targetOk}
      />
    </label>
    <p class={["hint", "small", targetOk ? "muted" : "error"]}>
      {targetOk && cents
        ? refillRule(cents)
        : `From ${usd(credits.MIN_TARGET_CENTS)} to ${usd(credits.MAX_TARGET_CENTS)}.`}
    </p>

    {#if !fake}
      <label>
        Monthly spending limit, in dollars
        <input
          type="text"
          inputmode="numeric"
          bind:value={budget}
          aria-invalid={!budgetOk}
        />
      </label>
      <p class={["hint", "small", budgetOk ? "muted" : "error"]}>
        {budgetOk
          ? "The most your wallet pays lexe.cloud in a month. The Lexe app asks you to approve it."
          : `Whole dollars, from ${usd(credits.MIN_BUDGET_USD * 100)} to ${usd(credits.MAX_BUDGET_USD * 100)}, and at least the target.`}
      </p>
    {/if}

    <div class="actions">
      <button type="submit" disabled={!valid || busy}>
        {busy
          ? "Connecting…"
          : way === "fake"
            ? "Connect fake wallet"
            : "Connect Lexe wallet"}
      </button>
      {#if oncancel}
        <button type="button" class="secondary" onclick={oncancel}>Cancel</button>
      {/if}
    </div>
  </form>
{/if}

{#if error}<p class="error" role="alert">{error}</p>{/if}

<style>
  fieldset {
    margin: 1rem 0 0;
    padding: 0;
    border: 0;
  }

  legend {
    margin-bottom: 0.5rem;
    font-weight: 500;
  }

  .connect label.way {
    flex-direction: row;
    align-items: flex-start;
    gap: 0.75rem;
    margin-top: 0.5rem;
    font-weight: 400;
    cursor: pointer;
  }

  .way > span {
    display: flex;
    flex-direction: column;
  }

  .way input {
    margin-top: 0.3rem;
  }

  input[type="text"] {
    max-width: 12rem;
  }

  .qr,
  details {
    margin-top: 1rem;
  }

  summary {
    cursor: pointer;
  }
</style>
