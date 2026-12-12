<script lang="ts">
import { signOut } from "../lib/actions";
import { dispatch } from "../lib/views.svelte";
import AuthLayout from "./AuthLayout.svelte";
import { MODEL_CONSENT } from "./modelConsent";

/**
 * Before an account's first use on this device, in its place: where what the
 * person sends goes, and their agreement, which the device keeps until it
 * signs out. Sign out asks first, as Settings' does, saying how the account,
 * with its `email` if any, signs back in.
 */
let { email }: { email: string | null } = $props();
</script>

<AuthLayout>
  <div class="consent">
    <h1>{MODEL_CONSENT.title}</h1>
    <div class="text">
      {#each MODEL_CONSENT.lines as line (line)}
        <p>{line}</p>
      {/each}
      <p>
        {#each MODEL_CONSENT.agreement as part (part)}
          {#if typeof part === "string"}
            {part}
          {:else}
            <a href={part.href} target="_blank" rel="noreferrer">{part.text}</a>
          {/if}
        {/each}
      </p>
    </div>
    <button
      type="button"
      class="wide"
      onclick={() => dispatch({ kind: "consent_to_models" })}
    >
      {MODEL_CONSENT.agree}
    </button>
    <button type="button" class="wide ghost" onclick={() => signOut(email)}>
      {MODEL_CONSENT.signOut}
    </button>
  </div>
</AuthLayout>

<style>
  .consent,
  .text {
    display: flex;
    flex-direction: column;
  }

  .consent {
    gap: var(--space-5);
  }

  h1 {
    font-size: var(--fs-xl);
  }

  .text {
    gap: var(--space-3);
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
</style>
