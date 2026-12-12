<script lang="ts">
import { flushSync } from "svelte";
import type { ConnectionProvider, Grant } from "../../wasm/lexe_bot_wasm.js";
import { disclosure, PRIVACY_POLICY } from "./connections";
import { connect } from "./signIn";

/**
 * The step before `provider`'s sign-in, in place of the button that asked
 * for it: what connecting `grants` to `home` gives, and who gets it. Only
 * "Agree and continue" starts the flow, and its click opens the sign-in's
 * tab. Cancel closes the step, and focuses the button that asked again.
 */
let {
  home,
  provider,
  grants,
  opener,
  close,
}: {
  home: string;
  provider: ConnectionProvider;
  grants: Grant[];
  /** The id of the button that asked. */
  opener: string;
  close: () => void;
} = $props();

const id = $props.id();
const said = $derived(disclosure(provider, grants));

function agree() {
  connect(home, provider, grants);
  close();
}

function cancel() {
  // The parent derives `opener` from what closing clears, so read it first.
  const button = opener;
  close();
  flushSync();
  document.getElementById(button)?.focus();
}
</script>

<section
  class="disclosure"
  aria-labelledby="{id}-title"
  tabindex="-1"
  {@attach (section) => section.focus()}
>
  <p id="{id}-title" class="title">{said.title}</p>
  {#each said.lines as line (line)}
    <p>{line}</p>
  {/each}
  <a href={PRIVACY_POLICY} target="_blank" rel="noreferrer">Privacy policy</a>
  <div class="buttons">
    <button type="button" class="sm" onclick={agree}>Agree and continue</button>
    <button type="button" class="ghost sm" onclick={cancel}>Cancel</button>
  </div>
</section>

<style>
  .disclosure {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-2);
    color: var(--text-2);
    font-size: var(--fs-sm);
  }

  .title {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }
</style>
