<script lang="ts">
import Link from "../../lib/Link.svelte";
import type { HostKind } from "../../lib/verify/api";
import {
  cardError,
  type Mark,
  type Outcome,
  rows,
  type Verdict,
  verdict,
} from "../../lib/verify/checks";

/** The checklist on `/verify` of a host of kind `kind`, as `outcome` has it. */
let {
  kind,
  title,
  about,
  outcome,
}: { kind: HostKind; title: string; about: string; outcome: Outcome } =
  $props();

/** Each mark has a symbol and a word, never colour alone. */
const MARKS: Record<Mark, { symbol: string; word: string }> = {
  pass: { symbol: "✓", word: "Passed" },
  fail: { symbol: "✗", word: "Failed" },
  pending: { symbol: "…", word: "Checking" },
  unchecked: { symbol: "–", word: "Not checked" },
};

const VERDICTS: Record<Verdict, string> = {
  checking: "Checking…",
  unchecked: "Not checked",
  trusted: "Trusted",
  untrusted: "Not trusted",
  fake: "Fake evidence",
};

const shown = $derived(verdict(outcome));
const error = $derived(cardError(outcome));
</script>

<article class="card host" aria-busy={shown === "checking"}>
  <div class="title-row">
    <h3>{title}</h3>
    <span class="pill status {shown}">{VERDICTS[shown]}</span>
  </div>
  <p class="muted small">{about}</p>

  {#if error}
    <p class={shown === "untrusted" ? "error" : "notice"}>{error}</p>
  {/if}
  {#if shown === "fake"}
    <p class="notice">
      This is a development server: its host's evidence is fake and proves
      nothing, so nothing here is checked.
    </p>
  {/if}

  <ul class="checks">
    {#each rows(kind, outcome) as row (row.id)}
      <li class={row.mark}>
        <span class="symbol" aria-hidden="true">{MARKS[row.mark].symbol}</span>
        <div class="check">
          <p class="check-title">
            <strong>{row.title}</strong>
            <span class="word">{MARKS[row.mark].word}</span>
          </p>
          {#if row.detail}
            <p class={["detail", row.mark === "fail" && "error"]}>
              {row.detail}
            </p>
          {/if}
          {#if row.evidence.length > 0}
            <dl>
              {#each row.evidence as { label, value } (label)}
                <dt>{label}</dt>
                <dd class="mono">{value}</dd>
              {/each}
            </dl>
          {/if}
          {#if row.link}
            <p class="detail">
              {#if row.link.href.startsWith("/")}
                <Link href={row.link.href}>{row.link.text}</Link>
              {:else}
                <a href={row.link.href}>{row.link.text}</a>
              {/if}
            </p>
          {/if}
        </div>
      </li>
    {/each}
  </ul>
</article>

<style>
  .host h3 {
    margin: 0;
    font-size: 1.125rem;
  }

  .host > p {
    margin: 0.5rem 0 0;
  }

  .checks {
    margin: 1rem 0 0;
    padding: 0;
    list-style: none;
  }

  .checks li {
    display: grid;
    grid-template-columns: 1.75rem 1fr;
    gap: 0.75rem;
    padding-block: 0.875rem;
    border-top: 1px solid var(--border);
  }

  .symbol {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 1.75rem;
    height: 1.75rem;
    border-radius: 50%;
    background: var(--lx-clear-b-50);
    font-weight: 700;
  }

  .pass .symbol {
    background: var(--lx-money-go-up-secondary);
  }

  .fail .symbol {
    color: var(--lx-error-text);
    background: var(--lx-clear-b-100);
  }

  .pending .symbol,
  .unchecked .symbol {
    color: var(--lx-fg-tertiary);
  }

  /* Lets long hex wrap inside the grid's column. */
  .check {
    min-width: 0;
  }

  /* The title wraps, so the mark's word stays at the right on a phone. */
  .check-title {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.75rem;
    margin: 0.125rem 0 0;
  }

  .word {
    flex: none;
    color: var(--lx-fg-secondary);
    font-size: 0.875rem;
  }

  .pass .word {
    color: var(--lx-foreground);
  }

  .fail .word {
    color: var(--lx-error-text);
  }

  .detail {
    margin: 0.375rem 0 0;
  }

  /* Each value under its label: hex reads better whole than beside one. */
  dl {
    display: block;
    margin: 0.5rem 0 0;
  }

  /* Darker than the site's labels, at this size, to tell hex apart. */
  dt {
    margin-top: 0.375rem;
    color: var(--lx-fg-secondary);
    font-size: 0.8125rem;
  }

  dd {
    font-size: 0.8125rem;
  }

  .title-row {
    gap: 0.75rem;
  }

  .pill.status {
    flex: none;
    white-space: nowrap;
  }

  .pill.status.trusted {
    background: var(--lx-money-go-up-secondary);
  }

  .pill.status.untrusted {
    background: var(--lx-clear-b-100);
  }

  .pill.status.fake,
  .pill.status.checking {
    background: var(--lx-warning-background);
  }
</style>
