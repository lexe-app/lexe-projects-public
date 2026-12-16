<script lang="ts">
import type { ModelView, PriceView } from "../../wasm/lexe_bot_wasm.js";

/**
 * What each of `models` costs, in credits per 1,000 words and per million
 * tokens, for the text it reads, the text it read recently and the text it
 * writes, and what those mean: a card's on the credit page, and a dialog's.
 * `id` is its heading's.
 */
let { id, models }: { id: string; models: ModelView[] } = $props();
</script>

{#snippet price({ per_words, per_tokens }: PriceView)}
  <td>
    {per_words}
    <span class="tokens">{per_tokens}</span>
  </td>
{/snippet}

<h2 {id} class="label">Model prices</h2>
<p>Models are priced in credits.</p>
<table aria-labelledby={id}>
  <thead>
    <tr>
      <th scope="col">Model</th>
      <th scope="col">Reads</th>
      <th scope="col">Recent</th>
      <th scope="col">Writes</th>
    </tr>
  </thead>
  <tbody>
    {#each models as model (model.id)}
      <tr>
        <th scope="row">{model.name}</th>
        {#if model.price}
          {@render price(model.price.reads)}
          {@render price(model.price.recent)}
          {@render price(model.price.writes)}
        {:else}
          <td class="none" colspan="3">No price yet</td>
        {/if}
      </tr>
    {/each}
  </tbody>
  <tfoot>
    <tr>
      <td></td>
      <td colspan="3">
        <div class="unit"><span>credits per 1,000 words*</span></div>
        <span class="tokens">credits per million tokens</span>
      </td>
    </tr>
  </tfoot>
</table>

<dl>
  <dt>Reads <span>(input)</span></dt>
  <dd>
    Text the model sees for the first time: your message, a file, a web page.
  </dd>
  <dt>Recent <span>(cached input)</span></dt>
  <!-- Tinfoil keeps a chat cached for no fixed time: one not used again
    typically goes within minutes, and at the tail within hours.
    https://docs.tinfoil.sh/sdk/prompt-caching -->
  <dd>
    Text the model read recently: the chat so far. A model remembers nothing,
    so the whole chat is sent again each time it replies or uses a tool. After
    a break of a few minutes to a few hours, it no longer counts as recent, and
    the next reply pays the Reads price for it once.
  </dd>
  <dt>Writes <span>(output)</span></dt>
  <dd>The reply, and the model's thinking before it.</dd>
</dl>

<p class="note">
  * Models charge by the token, not by the word. 1,000 words are about 1,400
  tokens.
</p>

<style>
  p,
  dd {
    color: var(--text-2);
    font-size: var(--fs-sm);
    text-wrap: pretty;
  }

  table {
    width: 100%;
    margin-block: var(--space-2);
    border-collapse: collapse;
    font-size: var(--fs-sm);
    font-variant-numeric: tabular-nums;
  }

  th,
  td {
    padding: var(--space-2) 0 var(--space-2) var(--space-3);
    border-bottom: 1px solid var(--border);
    font-weight: 400;
    text-align: right;
    vertical-align: baseline;
  }

  :is(th, td):first-child {
    padding-left: 0;
    text-align: left;
  }

  thead th {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    white-space: nowrap;
  }

  tbody :is(th, td) {
    color: var(--text-strong);
  }

  tbody .none {
    color: var(--text-muted);
  }

  /* Each price per million tokens, under its price per 1,000 words. */
  .tokens {
    display: block;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  /* The bracket closes the table in its place. */
  tbody tr:last-child :is(th, td) {
    border-bottom: 0;
  }

  tfoot td {
    padding-top: 0;
    border: 0;
    text-align: center;
  }

  /* The prices' unit, between the ends of a bracket under their columns. */
  .unit {
    display: flex;
    gap: var(--space-2);
    color: var(--text-strong);
    font-size: var(--fs-xs);
    white-space: nowrap;
  }

  .unit::before,
  .unit::after {
    flex: 1;
    height: 0.6em;
    border: solid var(--text-muted);
    border-width: 0 0 1px 1px;
    content: "";
  }

  .unit::after {
    border-width: 0 1px 1px 0;
  }

  /* Too narrow for the words between its ends: they go under it. */
  @media (max-width: 639px) {
    .unit {
      display: block;
    }

    .unit::before {
      display: block;
      margin-bottom: var(--space-1);
      border-width: 0 1px 1px;
    }

    .unit::after {
      content: none;
    }
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-2) var(--space-4);
    margin: 0;
  }

  dt {
    color: var(--text-strong);
    font-size: var(--fs-sm);
    font-weight: var(--fw-label);
  }

  /* Developers' word for it, under ours. */
  dt span {
    display: block;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: 400;
  }

  dd {
    margin: 0;
  }

  .note {
    margin-top: var(--space-2);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
</style>
