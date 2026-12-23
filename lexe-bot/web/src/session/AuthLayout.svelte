<script lang="ts">
import type { Snippet } from "svelte";
import ClientBadge from "../ui/ClientBadge.svelte";
import DeploymentTag from "../ui/DeploymentTag.svelte";
import Ghost from "../ui/Ghost.svelte";

/**
 * A signed-out page: the wordmark over a card, centred, and under it which
 * client the page runs.
 */
let { children }: { children: Snippet } = $props();
</script>

<main class="auth" id="main">
  <div class="column">
    <p class="brand">
      <span class="wordmark"><Ghost />lexe.bot<DeploymentTag /></span>
      <span class="tagline">
        An AI agent with its own computer. Only you can see your data.
      </span>
    </p>
    <div class="card">
      {@render children()}
    </div>
    <div class="footer"><ClientBadge /></div>
  </div>
</main>

<style>
  .auth {
    display: flex;
    flex: 1;
    justify-content: center;
    overflow-y: auto;
    padding: var(--space-12) var(--gutter) var(--space-8);
    background:
      radial-gradient(
        ellipse 80% 50% at 50% -10%,
        var(--accent-soft),
        transparent 70%
      ),
      var(--bg);
  }

  .column {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    width: min(100%, var(--w-card));
    margin: auto 0;
  }

  .brand {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    align-items: center;
    text-align: center;
  }

  .wordmark {
    --wordmark-size: 2rem;
  }

  .tagline {
    max-width: 20rem;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .card {
    padding: var(--space-8);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-md);
  }

  .footer {
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-align: center;
  }

  @media (max-width: 639px) {
    .auth {
      padding-top: var(--space-8);
    }

    .card {
      padding: var(--space-6) var(--space-5);
    }
  }
</style>
