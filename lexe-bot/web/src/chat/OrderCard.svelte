<script lang="ts">
import type { BlockContent, OrderStage } from "../../wasm/lexe_bot_wasm.js";
import { pageUrl } from "./markdown";

/**
 * An order the agent showed, as it stood then: its shop and number, a row
 * of its steps, each a mark and a word, those reached marked, or in their
 * place that it is delayed or cancelled; then what the shop said of it,
 * and its link.
 */
let {
  content,
}: {
  content: Extract<BlockContent, { kind: "order" }>;
} = $props();

/** The steps an order goes through, in order. */
const STEPS: [OrderStage, string][] = [
  ["ordered", "Ordered"],
  ["shipped", "Shipped"],
  ["out_for_delivery", "Out for delivery"],
  ["delivered", "Delivered"],
];
/** The most items drawn, as the core gives. */
const MAX_ITEMS = 6;

const order = $derived(content.order);
/** The step reached, or -1 for an order delayed or cancelled. */
const reached = $derived(STEPS.findIndex(([stage]) => stage === order.stage));
const stopped = $derived(
  order.stage === "delayed"
    ? "Delayed"
    : order.stage === "cancelled"
      ? "Cancelled"
      : null,
);
const href = $derived(order.link ? pageUrl(order.link) : null);
const tracks = $derived(
  ["shipped", "out_for_delivery", "delayed"].includes(order.stage),
);
</script>

<section class="order" aria-label={`Order from ${order.shop}`}>
  <header>
    <span class="shop">{order.shop}</span>
    {#if order.number}<span class="number">Order {order.number}</span>{/if}
  </header>

  {#if stopped}
    <p class="stopped">{stopped}</p>
  {:else}
    <ol class="steps" aria-label={`Stage: ${STEPS[reached][1]}`}>
      {#each STEPS as [stage, word], index (stage)}
        <li
          class={[index <= reached && "reached"]}
          aria-current={index === reached ? "step" : undefined}
        >
          <span class="mark" aria-hidden="true">
            {index <= reached ? "●" : "○"}
          </span>
          {word}
        </li>
      {/each}
    </ol>
  {/if}

  {#if order.items.length}
    <ul class="items">
      {#each order.items.slice(0, MAX_ITEMS) as item, index (index)}
        <li>{item}</li>
      {/each}
    </ul>
  {/if}

  <dl class="facts">
    {#if order.total}<dt>Total</dt><dd>{order.total}</dd>{/if}
    {#if order.placed}<dt>Placed</dt><dd>{order.placed}</dd>{/if}
    {#if order.arrives}
      <dt>{order.stage === "delivered" ? "Arrived" : "Arrives"}</dt>
      <dd>{order.arrives}</dd>
    {/if}
    {#if order.carrier}<dt>Carrier</dt><dd>{order.carrier}</dd>{/if}
    {#if order.tracking}
      <dt>Tracking</dt>
      <dd class="tracking">{order.tracking}</dd>
    {/if}
  </dl>

  {#if href}
    <a {href} target="_blank" rel="noopener noreferrer nofollow">
      {tracks ? "Track order" : "View order"}
    </a>
  {/if}
</section>

<style>
  .order {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    max-width: var(--w-card);
    padding: var(--space-4);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    font-size: var(--fs-sm);
    overflow-wrap: anywhere;
  }

  header {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    align-items: baseline;
    justify-content: space-between;
  }

  .shop {
    color: var(--text-strong);
    font-size: var(--fs-base);
    font-weight: var(--fw-strong);
  }

  .number {
    color: var(--text-2);
  }

  .steps {
    display: grid;
    /* Each at least as wide as its longest word. */
    grid-template-columns: repeat(4, minmax(min-content, 1fr));
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
    color: var(--text-muted);
    overflow-wrap: normal;
  }

  .steps li {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    line-height: 1.3;
  }

  .steps li.reached {
    color: var(--text-strong);
  }

  .steps li[aria-current="step"] {
    font-weight: var(--fw-strong);
  }

  .stopped {
    margin: 0;
    color: var(--text-strong);
    font-weight: var(--fw-strong);
  }

  .items {
    margin: 0;
    padding-left: var(--space-4);
    color: var(--text);
  }

  .facts {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-1) var(--space-3);
    margin: 0;
  }

  dt {
    color: var(--text-2);
  }

  dd {
    margin: 0;
    color: var(--text);
  }

  .tracking {
    font-family: var(--font-mono);
    user-select: text;
  }

  a {
    align-self: flex-start;
    font-weight: var(--fw-label);
  }
</style>
