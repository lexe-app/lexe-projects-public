<script lang="ts">
import { clientKind } from "../lib/client";
import { deploymentTag } from "../lib/deployment";

// A literal space separates the name and tag for screen readers.
const tag = deploymentTag(clientKind);
</script>

{#if tag}
  {" "}<span class="deployment-tag">{tag}</span>
{/if}

<style>
  .deployment-tag {
    display: inline-block;
    padding: 0.12em 0.5em;
    border-radius: var(--radius-pill);
    background: var(--accent);
    color: var(--bg);
    font-family: var(--font-sans);
    font-size: 0.6em;
    font-style: normal;
    font-weight: var(--fw-strong);
    letter-spacing: normal;
    line-height: 1.2;
    vertical-align: middle;
  }
</style>
