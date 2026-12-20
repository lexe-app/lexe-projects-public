<script lang="ts">
import type { CreditsView } from "../../wasm/lexe_bot_wasm.js";
import { dispatch, views } from "../lib/views.svelte";
import { confirmDialog } from "../ui/confirm";
import Icon from "../ui/Icon.svelte";
import { keepFocus } from "../ui/refocus.svelte";
import Spinner from "../ui/Spinner.svelte";
import Switch from "../ui/Switch.svelte";
import Chooser from "./Chooser.svelte";
import ExtraCredits from "./ExtraCredits.svelte";
import {
  type Choice,
  cantPay,
  chooserRows,
  keyOf,
  methodOf,
  payLabel,
  payWith,
  planPayer,
  renews,
  useLabel,
} from "./methods";
import PaymentPanel from "./PaymentPanel.svelte";
import { opensStripe } from "./payment";
import {
  close,
  dismissPayment,
  isOpen,
  payAgain,
  paymentIn,
  places,
  setPlanMethod,
  startPayment,
} from "./places.svelte";
import {
  APP_STORE_METHOD,
  APPLE_SUBSCRIPTIONS,
  allowanceLine,
  appleRenews,
  appleRetryCard,
  dueCard,
  END_NOW,
  endedWords,
  headline,
  lastPlanLine,
  managesAtApple,
  methodHint,
  planKind,
  planOffer,
  renewalLine,
  restartHint,
  termsLine,
  UNKNOWN_PLAN,
} from "./plan";

/**
 * The plan. Not subscribed, its offer and a way to start it; subscribed,
 * where it stands and this week's credits, then the extra
 * credits, then its payment method and its renewal; ended, when its
 * computer goes and a way to restart it. Without the plan, the extra
 * credits left, if any are.
 */
let {
  credits,
  labelledby,
}: {
  credits: CreditsView;
  /** The id of a heading outside that names the panel, which then has none. */
  labelledby?: string;
} = $props();

const id = $props.id();
const kind = $derived(planKind(credits));
const standing = $derived(credits.plan?.standing ?? null);
const due = $derived(standing?.kind === "due" ? standing.due : null);
const offer = $derived(credits.offer);
/** The plan's chooser: to start or restart it, or for its method. */
const choosing = $derived(kind !== "unknown" && isOpen("plan", credits));
/** Whether a chooser has anything to pay by; without, none opens. */
const canPay = $derived(chooserRows(credits, {}).length > 0);
/** The plan's method as its row shows it, able to pay or not. */
const method = $derived(methodOf(credits, credits.methods.plan));
const payer = $derived(planPayer(credits));
const card = $derived(
  due ? dueCard(due, places.tried) : appleRetryCard(credits),
);
/** Apple renews the plan, which only Apple's subscriptions change. */
const atApple = $derived(appleRenews(credits));
/** "Retry now"'s payment, which shows in its place. */
const retrying = $derived(paymentIn("retry", credits));
const renewal = $derived(renewalLine(credits));
const change = $derived(credits.changing);
/** The button that acted last here, which takes focus back as it closes. */
let opener: "start" | "change" | "retry" | null = null;
/** The chooser opened by a click here, which then takes focus. */
let opened = $state(false);
let section = $state<HTMLElement>();
let titleEl = $state<HTMLElement>();
let startButton = $state<HTMLButtonElement>();
let changeButton = $state<HTMLButtonElement>();
let retryButton = $state<HTMLButtonElement>();
let retryPayment = $state<HTMLElement>();

// Focus that went with what closed goes to the button that acted, or,
// once that went as the plan changed, to the panel's heading; "Retry now"'s
// goes to its payment. An open chooser keeps it, as extra credits do theirs.
keepFocus(
  (focused) => !!section?.contains(focused) && !focused.closest(".extra"),
  () => [credits, choosing],
  () => {
    if (choosing) return null;
    if (retryPayment) {
      const control = "a[href], button";
      return retryPayment.querySelector<HTMLElement>(control) ?? retryPayment;
    }
    const button =
      opener &&
      { start: startButton, change: changeButton, retry: retryButton }[opener];
    return button?.isConnected ? button : titleEl;
  },
);

function open(from: "start" | "change") {
  opener = from;
  opened = true;
  places.open.add("plan");
}

function start(choice: Choice) {
  const by = payWith(choice);
  startPayment("plan", { kind: "pay_plan", by }, credits);
}

/**
 * Pays what is due with `choice`, or else makes it the plan's method; the
 * same method again changes nothing, but on a free plan, whose renewal it
 * turns on.
 */
function changeMethod(choice: Choice) {
  const by = payWith(choice);
  if (due) return startPayment("plan", { kind: "pay_plan", by }, credits);
  const free = standing?.kind === "active" && standing.free;
  const picked = credits.methods.plan;
  if (picked && keyOf(picked) === keyOf(by) && !free) {
    return close("plan", credits);
  }
  const intent = { kind: "set_plan_method", by } as const;
  if (opensStripe(intent, credits)) startPayment("plan", intent, credits);
  else setPlanMethod(by);
}

function retry() {
  opener = "retry";
  startPayment("retry", { kind: "retry_plan" }, credits);
}

/**
 * Turns renewal on or off; off once the paid time is over ends the plan,
 * once confirmed.
 */
async function switchRenewal(on: boolean) {
  opener = null;
  if (!on && due && !(await confirmDialog(END_NOW))) return;
  dispatch({ kind: "set_renewal", renews: on });
}
</script>

{#snippet payChooser(hint: string | null, price: string)}
  <Chooser
    {credits}
    place="plan"
    legend="How do you want to pay?"
    picked={credits.methods.plan}
    {hint}
    label={(choice) => payLabel(choice, price)}
    focus={opened}
    act={start}
    oncancel={() => close("plan", credits)}
  />
{/snippet}

<!-- Apple's subscriptions, where the plan Apple renews is cancelled or
  renewed, in a new tab. -->
{#snippet manage()}
  <a
    class="button secondary sm"
    href={APPLE_SUBSCRIPTIONS}
    target="_blank"
    rel="noopener noreferrer"
  >
    Manage
  </a>
{/snippet}

{#snippet startButtonFor(label: string, wide: boolean)}
  {#if canPay}
    <button
      type="button"
      class={{ wide }}
      bind:this={startButton}
      onclick={() => open("start")}
    >
      {label}
    </button>
  {/if}
{/snippet}

<section
  class="card plan"
  aria-labelledby={labelledby ?? `${id}-title`}
  bind:this={section}
>
  {#if !labelledby}
    <h2 id="{id}-title" class="label" tabindex="-1" bind:this={titleEl}>
      Plan
    </h2>
  {/if}

  {#if kind === "unknown"}
    <p>{UNKNOWN_PLAN}</p>
  {:else if kind === "none"}
    {@const last = lastPlanLine(credits, views.homes, { full: !labelledby })}
    {@const { price, covers, after, includes } = planOffer(offer)}
    {#if last}
      <!-- On the new chat's page, whose lead says the computer went, only
        when the plan ended. -->
      <p class="last">{last}</p>
    {/if}
    <div class="offer">
      <p class="price"><strong>{price}</strong> {covers}</p>
      <p class="after">{after}</p>
      <ul>
        {#each includes as line (line)}
          <li><Icon name="check" size={16} /> {line}</li>
        {/each}
      </ul>
    </div>
    {#if choosing}
      {@render payChooser(null, offer.plan_price)}
    {:else}
      {@render startButtonFor("Start the plan", true)}
    {/if}
    <ExtraCredits {credits} />
  {:else if kind === "ended" && standing?.kind === "ended"}
    {@const words = endedWords(standing)}
    <div class="stands">
      <p class="headline">{words.headline}</p>
      {#if words.why}<p class="soft">{words.why}</p>{/if}
    </div>
    <div class="callout warn" role="note">
      <Icon name="alert" size={16} />
      <p>{words.deleted}</p>
    </div>
    <div class="next">
      {#if choosing}
        {@render payChooser(
          restartHint(standing.comeback, offer, standing.on),
          standing.comeback.price,
        )}
      {:else}
        {@render startButtonFor("Restart the plan", false)}
      {/if}
    </div>
    <ExtraCredits {credits} />
  {:else}
    {@const allowance = credits.plan?.allowance ?? null}
    <div class="stands">
      <p class="headline">{headline(credits)}</p>
      {#if card}
        <div class={["callout", card.tone]} role="alert">
          <Icon name="alert" size={16} />
          <div class="callout-text">
            <p class="title">{card.heading}</p>
            {#if card.said.length}
              <div class="said">
                {#each card.said as line (line)}<p>{line}</p>{/each}
              </div>
            {/if}
            <p>{card.after}</p>
            {#if standing?.kind === "retrying"}
              <div class="retry">
                {@render manage()}
              </div>
            {:else if retrying}
              <div class="payment" tabindex="-1" bind:this={retryPayment}>
                <PaymentPanel
                  payment={retrying}
                  ondismiss={dismissPayment}
                  onagain={() => payAgain("retry", credits)}
                />
              </div>
            {:else if payer}
              <div class="retry">
                <button
                  type="button"
                  class="secondary sm"
                  bind:this={retryButton}
                  onclick={retry}
                >
                  Retry now
                </button>
              </div>
            {/if}
          </div>
        </div>
      {/if}
      <p class="soft">{termsLine(offer)}</p>
      {#if allowance}
        <div class="allowance">
          <div
            class={["meter", allowance.used_up && "warn"]}
            role="progressbar"
            aria-label="Weekly credits"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={allowance.percent_used}
          >
            <span style:width="{allowance.percent_used}%"></span>
          </div>
          <p class="hint">{allowanceLine(allowance)}</p>
        </div>
      {/if}
    </div>

    <ExtraCredits {credits} />

    <div class="settings">
      <div class="setting">
        <div class="setting-head">
          <div class="setting-text">
            <p class="name" id="{id}-method">Payment method</p>
            {#if atApple}
              <p class="value">{APP_STORE_METHOD}</p>
            {:else if !choosing}
              {#if method}
                {@const why = method.wallet && cantPay(method.wallet)}
                <p class="value">
                  <Icon name={method.wallet ? "wallet" : "card"} size={16} />
                  {method.name}
                </p>
                {#if why}<p class="why">{why}</p>{/if}
              {:else}
                <p class="value none">None yet</p>
              {/if}
            {/if}
          </div>
          {#if !choosing && canPay && !atApple}
            <button
              type="button"
              class="secondary sm"
              aria-describedby="{id}-method"
              bind:this={changeButton}
              onclick={() => open("change")}
            >
              {method ? "Change" : "Choose"}
            </button>
          {/if}
        </div>
        {#if choosing}
          <Chooser
            {credits}
            place="plan"
            legend="Payment method"
            legendAs="hidden"
            picked={credits.methods.plan}
            hint={methodHint(credits)}
            label={(choice) =>
              due ? payLabel(choice, due.price) : useLabel(choice)}
            busy={change?.kind === "plan_method" ? "Saving…" : null}
            focus={opened}
            act={changeMethod}
            oncancel={() => close("plan", credits)}
          />
        {/if}
      </div>

      <div class="setting">
        <div class="setting-head">
          <div class="setting-text">
            <label class="name" for="{id}-renew">Renew automatically</label>
            {#if renewal}
              <p class="hint" id="{id}-renew-line">{renewal}</p>
            {/if}
            {#if managesAtApple(credits)}
              <div class="manage">{@render manage()}</div>
            {/if}
          </div>
          {#if !atApple}
            <div class="control">
              {#if change?.kind === "renewal"}<Spinner size={14} />{/if}
              <Switch
                id="{id}-renew"
                checked={renews(credits)}
                disabled={!payer}
                busy={change?.kind === "renewal"}
                describedby={renewal ? `${id}-renew-line` : undefined}
                onchange={switchRenewal}
              />
            </div>
          {/if}
        </div>
      </div>
    </div>
  {/if}
</section>

<style>
  .plan h2 {
    outline: none;
  }

  .plan p {
    color: var(--text-strong);
    text-wrap: pretty;
  }

  .plan .soft,
  .plan .last {
    color: var(--text-2);
  }

  .plan .last {
    margin-bottom: var(--space-2);
  }

  .plan .hint {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .headline {
    font-size: var(--fs-xl);
    font-weight: var(--fw-strong);
    letter-spacing: -0.015em;
    line-height: 1.25;
  }

  /* Where it stands: the headline, a failed payment, the terms and the
   * week's credits, as one group. */
  .stands {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .stands > .callout {
    margin: var(--space-2) 0 var(--space-1);
  }

  .allowance {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-3);
  }

  .offer {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .price {
    font-size: var(--fs-lg);
  }

  .price strong {
    margin-right: var(--space-1);
    font-size: 2.5rem;
    font-weight: 650;
    letter-spacing: -0.03em;
    line-height: 1.1;
  }

  .plan .after {
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .offer ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin: var(--space-4) 0;
    padding: var(--space-4) 0 0;
    border-top: 1px solid var(--border);
    list-style: none;
  }

  .offer li {
    display: flex;
    gap: var(--space-3);
    color: var(--text-strong);
    text-wrap: pretty;
  }

  /* On its line's first row, if the line wraps. */
  .offer li :global(svg) {
    flex: none;
    margin-top: 0.3rem;
    color: var(--ok-text);
  }

  .next {
    margin-top: var(--space-1);
  }

  .callout.warn > :global(svg) {
    color: var(--warn-text);
  }

  /* A failed payment: its heading, what was said of it, what follows, and
   * what may be done. */
  .callout-text {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
  }

  .callout .title {
    font-weight: var(--fw-strong);
  }

  .said {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin-top: calc(-1 * var(--space-1));
  }

  .retry,
  .manage {
    margin-top: var(--space-1);
  }

  /* Focused only to keep focus as what held it goes. */
  .payment {
    outline: none;
  }

  /* Its two settings, under one rule. */
  .settings {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
    margin-top: var(--space-3);
    padding-top: var(--space-5);
    border-top: 1px solid var(--border);
  }

  .setting {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .setting-head {
    display: flex;
    gap: var(--space-4);
    align-items: center;
    justify-content: space-between;
  }

  .setting-text {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .name {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .plan .value {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-2);
  }

  .plan .value > :global(svg) {
    color: var(--text-muted);
  }

  .plan .value.none {
    color: var(--text-muted);
  }

  .plan .why {
    color: var(--warn-text);
    font-size: var(--fs-sm);
  }

  .control {
    display: flex;
    flex: none;
    gap: var(--space-2);
    align-items: center;
    color: var(--text-muted);
  }
</style>
