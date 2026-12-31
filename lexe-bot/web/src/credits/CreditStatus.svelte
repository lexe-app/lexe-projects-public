<script lang="ts">
import type { CreditsSummary } from "../../wasm/lexe_bot_wasm.js";
import { now } from "../lib/clock.svelte";
import { followLink } from "../lib/router.svelte";
import Icon from "../ui/Icon.svelte";
import { balanceLine, refillLine } from "./simple";

let { summary }: { summary: CreditsSummary } = $props();

const left = $derived(balanceLine(summary));
const refill = $derived(refillLine(summary, now()));
</script>

<div class="status">
  <a
    href="/credits"
    aria-label={refill
      ? `${left}, ${refill[0].toLowerCase()}${refill.slice(1)}.`
      : left}
    onclick={(e) => followLink(e, "/credits")}
  >
    <span class="words" aria-hidden="true">
      <strong class:low={summary.standing.kind === "low"}>{left}</strong>
      {#if refill}
        <span class="refill"> · {refill}</span>
      {/if}
    </span>
    <Icon name="chevron" size={14} />
  </a>
</div>

<style>
.status {
  display: flex;
}

a {
  display: inline-flex;
  min-height: 2.75rem;
  max-width: 100%;
  align-items: center;
  gap: var(--space-2);
  padding: 0 var(--space-2);
  color: var(--text-2);
  font-size: var(--fs-sm);
  text-decoration: none;
  border-radius: var(--radius);
}

a:hover {
  background: var(--surface-2);
}

strong {
  color: var(--text-strong);
  font-weight: var(--fw-strong);
}

strong.low {
  color: var(--warn-text);
}

.refill {
  color: var(--text-muted);
}
</style>
