<script lang="ts">
import type { ErrorView } from "../../wasm/lexe_bot_wasm.js";
import Icon from "../ui/Icon.svelte";
import Spinner from "../ui/Spinner.svelte";
import AuthLayout from "./AuthLayout.svelte";

/**
 * A page that says why the app can't go on here, with one way forward, and
 * perhaps a quieter second. Each shows as under way once taken: the next
 * session replaces the page.
 */
let {
  title,
  body,
  error,
  action,
  onaction,
  second = null,
}: {
  title: string;
  body: string;
  /** The core's own words on it, if any. */
  error: ErrorView | null;
  action: string;
  onaction: () => void;
  /** The second way, which may ask first: `take` gives whether it was taken. */
  second?: { label: string; take: () => Promise<boolean> } | null;
} = $props();

let busy = $state(false);
let secondBusy = $state(false);
</script>

<AuthLayout>
  <div class="notice">
    <h1>{title}</h1>
    <p class="lead">{body}</p>
    {#if error}
      <div class="callout" role="note">
        <Icon name="alert" size={16} />
        <p>{error.message}</p>
      </div>
    {/if}
    <button
      type="button"
      class="wide"
      disabled={busy}
      onclick={() => {
        busy = true;
        onaction();
      }}
    >
      {#if busy}<Spinner size={14} />{/if}
      {action}
    </button>
    {#if second}
      {@const { label, take } = second}
      <button
        type="button"
        class="wide ghost"
        disabled={secondBusy}
        onclick={async () => {
          secondBusy = await take();
        }}
      >
        {#if secondBusy}<Spinner size={14} />{/if}
        {label}
      </button>
    {/if}
  </div>
</AuthLayout>

<style>
  .notice {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  h1 {
    font-size: var(--fs-xl);
  }

  .lead {
    margin-top: calc(-1 * var(--space-3));
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
</style>
