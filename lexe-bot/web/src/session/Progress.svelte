<script lang="ts">
import type {
  SessionStep,
  SessionTask,
  SessionView,
} from "../../wasm/lexe_bot_wasm.js";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";

/** A session task's steps: those done, the one under way, those to come. */
let {
  working,
}: { working: Extract<SessionView, { kind: "working" }> } = $props();

const TITLES: Record<SessionTask, string> = {
  sign_up: "Creating your account",
  sign_in: "Signing in",
  recover: "Recovering your account",
  unlock: "Unlocking",
  sign_out: "Signing out",
};

const LABELS: Record<SessionStep, string> = {
  contacting: "Contacting lexe.bot",
  stretching: "Checking your password",
  unlocking: "Unlocking your account",
  syncing: "Loading your chats",
  clearing: "Clearing this device",
};

const { task, step, steps } = $derived(working);
const at = $derived(steps.indexOf(step));
</script>

<div class="progress" role="status" aria-live="polite">
  <h1>{TITLES[task]}…</h1>
  <ol>
    {#each steps as s, i (s)}
      <li class={i < at ? "done" : i === at ? "now" : "next"}>
        <span class="mark">
          {#if i < at}
            <Icon name="check" size={14} stroke={2.5} />
          {:else if i === at}
            <Spinner size={14} />
          {/if}
        </span>
        {LABELS[s]}
        {#if i <= at}
          <span class="sr-only">{i < at ? "(done)" : "(now)"}</span>
        {/if}
      </li>
    {/each}
  </ol>
  {#if step === "stretching"}
    <p class="hint">
      Checking your password takes a few seconds on purpose, so that guessing
      your password takes far longer.
    </p>
  {/if}
</div>

<style>
  .progress {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  h1 {
    font-size: var(--fs-xl);
  }

  ol {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  li.now {
    color: var(--text-strong);
    font-weight: var(--fw-label);
  }

  li.done {
    color: var(--text-2);
  }

  .mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 1.5rem;
    height: 1.5rem;
    border: 1px solid var(--border-strong);
    border-radius: 50%;
  }

  .done .mark {
    border-color: transparent;
    background: var(--ok-soft);
    color: var(--ok-text);
  }

  .now .mark {
    border-color: transparent;
  }

  .hint {
    font-size: var(--fs-sm);
  }
</style>
