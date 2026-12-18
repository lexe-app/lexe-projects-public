<script lang="ts">
import { macAppZip, STAGING_BUILDS } from "../lib/apps";
import { clientKind } from "../lib/client";

/**
 * A line that offers the Mac app: prod's own download, or staging's builds
 * on GitHub. The fake's and dev's clients show none.
 */
let { class: className }: { class?: string } = $props();
</script>

{#if clientKind === "prod"}
  <p class={className}>
    lexe.bot is also an app for a Mac with Apple silicon.
    <!-- Safari leaves a new tab blank once a download starts, so this
      downloads in place. -->
    <a href={macAppZip(location.origin)} download>Download the app</a>
  </p>
{:else if clientKind === "staging"}
  <p class={className}>
    lexe.bot is also an app for a Mac with Apple silicon. Download it from
    <a href={STAGING_BUILDS} target="_blank" rel="noopener">lexe.bot staging</a>
    on GitHub.
  </p>
{/if}

<style>
  a {
    white-space: nowrap;
  }
</style>
