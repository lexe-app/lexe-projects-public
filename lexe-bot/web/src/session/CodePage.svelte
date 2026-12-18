<script lang="ts">
import { takeToken } from "../reset/token";
import { copyWithToast } from "../ui/clipboard";
import Spinner from "../ui/Spinner.svelte";
import AuthLayout from "./AuthLayout.svelte";
import { handOver, parseCode } from "./mailedCode";

/**
 * The page a code mail's link opens, `/code#<code>`, signed in or out: it
 * hands the code to the tab of this browser that waits for it, or, where
 * none answers, shows it to be entered where the user asked for it.
 */

const code = parseCode(takeToken() ?? "");
/** Whether a waiting tab took the code, once one answered or none did. */
let taken = $state<boolean | null>(null);

if (code) handOver(code).then((answered) => (taken = answered));
</script>

<AuthLayout>
  <div class="code-page">
    {#if !code}
      <h1>No code here</h1>
      <p class="lead">This link holds no code. Use the code in your mail.</p>
    {:else if taken === null}
      <p class="handing" role="status">
        <Spinner size={14} /> Looking for the tab where you asked for the code
      </p>
    {:else if taken}
      <h1>Code entered</h1>
      <p class="lead">
        Go back to the tab where you asked for the code. You can close this
        tab.
      </p>
    {:else}
      <h1>Your code</h1>
      <div class="code">
        <span class="mono">{code}</span>
        <button
          type="button"
          class="secondary"
          onclick={() => copyWithToast(code, "Copied the code")}
        >
          Copy
        </button>
      </div>
      <p class="lead">
        If you asked for the code in another tab of this browser, that tab
        enters the code by itself. Otherwise, enter the code in the app,
        terminal or browser where you asked for the code.
      </p>
    {/if}
  </div>
</AuthLayout>

<style>
  .code-page {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  h1 {
    font-size: var(--fs-xl);
  }

  .lead {
    color: var(--text-2);
  }

  .handing {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .code {
    display: flex;
    gap: var(--space-4);
    align-items: center;
    justify-content: space-between;
    padding: var(--space-4);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .code .mono {
    color: var(--text-strong);
    font-size: var(--fs-2xl);
    letter-spacing: 0.05em;
  }
</style>
