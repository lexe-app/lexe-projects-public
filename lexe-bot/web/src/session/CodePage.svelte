<script lang="ts">
import { onDestroy, untrack } from "svelte";
import { takeToken } from "../reset/token";
import { copyWithToast } from "../ui/clipboard";
import Spinner from "../ui/Spinner.svelte";
import AuthLayout from "./AuthLayout.svelte";
import { handOver, parseCode } from "./mailedCode";

/**
 * The page a code mail's link opens, `/code#<code>`, signed in or out: it
 * hands the code to the tab of this browser that waits for it, or, where
 * none answers, shows it to be entered where the user asked for it, until a
 * tab takes it after all. For a code that the app asked for, `/code/app#...`,
 * it hands nothing over, as a tab at a code step of its own would spend a
 * try on it: it only shows the code.
 */
let { app }: { app: boolean } = $props();

const code = parseCode(takeToken() ?? "");
/** Whether the code goes to a waiting tab, which it does for the page's life. */
const toTab = untrack(() => !app);
/** Whether a waiting tab took the code; null until one does or time is up. */
let taken = $state<boolean | null>(toTab ? null : false);

if (code && toTab) onDestroy(handOver(code, (settled) => (taken = settled)));
</script>

<AuthLayout>
  <div class="code-page">
    {#if !code}
      <h1>No code here</h1>
      <p class="lead">This link holds no code. Use the code in your mail.</p>
    {:else}
      <!-- One element through every state, so that each change is announced.
        The code stays out of it, to be read once. -->
      <div class="state" role="status">
        {#if taken === null}
          <p class="handing">
            <Spinner size={14} /> Looking for the tab where you asked for the
            code
          </p>
        {:else if taken}
          <h1>Code entered</h1>
          <p class="lead">
            Go back to the tab where you asked for the code. You can close this
            tab.
          </p>
        {:else}
          <h1>Your code</h1>
        {/if}
      </div>
    {/if}
    {#if code && taken === false}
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
        {#if toTab}
          Enter the code where you asked for it. If that was another tab of
          this browser, the tab enters the code by itself.
        {:else}
          Enter the code in the app, where you asked for it.
        {/if}
      </p>
    {/if}
  </div>
</AuthLayout>

<style>
  .code-page,
  .state {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  h1 {
    font-size: var(--fs-xl);
  }

  .lead {
    color: var(--text-2);
    text-wrap: pretty;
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
