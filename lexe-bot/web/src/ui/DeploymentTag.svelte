<script lang="ts">
import { version } from "../../package.json";
import { clientKind } from "../lib/client";
import { deploymentTag } from "../lib/deployment";

/**
 * A test deployment's tag after the name, and under them, on staging, the
 * release the page runs.
 */

// Literal spaces separate the name, tag and release for screen readers.
const tag = deploymentTag(clientKind);
const release = clientKind === "staging" ? version : null;
</script>

{#if tag}
  {" "}<span class="deployment-tag">{tag}</span>
{/if}
{#if release}
  {" "}<span class="release">{release}</span>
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

  .release {
    display: block;
    margin-block: 0.125rem;
    color: var(--text-muted);
    font-family: var(--font-sans);
    font-size: var(--fs-xs);
    font-style: normal;
    font-weight: var(--fw-label);
    letter-spacing: normal;
    line-height: 1.2;
  }
</style>
